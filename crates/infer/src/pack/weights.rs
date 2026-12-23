use std::collections::BTreeSet;
use std::path::Path;

use sift_core::num::wide;
use sift_core::time::Deadline;
use sift_model::weights::{Layout, Recorded, Scalar};
use sift_store::files::Files;

use crate::pack::PackFault;
use crate::pack::precision::{Precision, halved};
use crate::pack::text::quoted;

pub(crate) const WEIGHT_FILE: &str = "weights.safetensors";
const HALF_PAIR: usize = 2;
const FLOAT_PAIR: usize = 4;
const HALF_SIGN: u16 = 0x8000;
const HALF_EXPONENT: u16 = 0x7c00;
const HALF_MANTISSA: u16 = 0x03ff;
const HALF_INFINITY: u32 = 0x7f80_0000;
const MLP_DIVISOR: f32 = 8.0;
pub(crate) const STREAM_DIVISOR: f32 = MLP_DIVISOR * MLP_DIVISOR;
const EMBEDDING_WEIGHT: &str = "embed_tokens.weight";

struct Divided {
    ending: &'static str,
    by: f32,
}

const DIVIDED: [Divided; 3] = [
    Divided { ending: ".self_attn.o_proj.weight", by: STREAM_DIVISOR },
    Divided { ending: ".mlp.up_proj.weight", by: MLP_DIVISOR },
    Divided { ending: ".mlp.down_proj.weight", by: MLP_DIVISOR },
];

pub(crate) fn prefix_of(layout: &Layout) -> &'static str {
    if layout.tensors().iter().any(|tensor| tensor.name.starts_with("model.")) { "model." } else { "" }
}

pub(crate) struct WeightEntry {
    pub(crate) name: String,
    pub(crate) recorded: Recorded,
    pub(crate) offset: u64,
    pub(crate) length: u64,
}

pub(crate) struct PlannedWeights {
    pub(crate) start: u64,
    pub(crate) front: Vec<u8>,
    pub(crate) entries: Vec<WeightEntry>,
    pub(crate) precision: Precision,
}

pub(crate) fn planned(
    layout: &Layout,
    needed: &BTreeSet<String>,
    precision: Precision,
) -> Result<PlannedWeights, PackFault> {
    let mut entries = Vec::new();
    let mut offset = 0_u64;
    let mut header = String::from("{");
    for (place, name) in needed.iter().enumerate() {
        let Some(recorded) = layout.tensor(name) else { return Err(PackFault::MissingWeight(name.clone())) };
        let length = target_length(name, recorded, precision)?;
        let too_big = PackFault::WeightExtent(name.clone());
        let end = offset.checked_add(length).ok_or(too_big)?;
        if place > 0 {
            header.push(',');
        }
        let entry = WeightEntry { name: name.clone(), recorded: recorded.clone(), offset, length };
        push_entry(&mut header, &entry, precision.spelling());
        entries.push(entry);
        offset = end;
    }
    header.push('}');
    let bytes = header.into_bytes();
    let header_len = wide(bytes.len());
    let too_big = PackFault::WeightExtent(String::from("the header"));
    let start = 8_u64.checked_add(header_len).ok_or(too_big)?;
    let mut front = Vec::with_capacity(bytes.len().saturating_add(8));
    front.extend(header_len.to_le_bytes());
    front.extend(bytes);
    Ok(PlannedWeights { start, front, entries, precision })
}

fn target_length(name: &str, recorded: &Recorded, precision: Precision) -> Result<u64, PackFault> {
    let count_too_big = PackFault::WeightExtent(name.to_owned());
    let count = recorded.shape.iter().try_fold(1_u64, |total, side| total.checked_mul(*side)).ok_or(count_too_big)?;
    let length_too_big = PackFault::WeightExtent(name.to_owned());
    count.checked_mul(precision.bytes()).ok_or(length_too_big)
}

fn push_entry(header: &mut String, entry: &WeightEntry, spelling: &str) {
    header.push_str(&quoted(&entry.name));
    header.push_str(":{\"dtype\":\"");
    header.push_str(spelling);
    header.push_str("\",\"shape\":[");
    let sides: Vec<String> = entry.recorded.shape.iter().map(ToString::to_string).collect();
    header.push_str(&sides.join(","));
    header.push_str("],\"data_offsets\":[");
    header.push_str(&entry.offset.to_string());
    header.push(',');
    header.push_str(&(entry.offset.saturating_add(entry.length)).to_string());
    header.push_str("]}");
}

struct ScalarName {
    scalar: Scalar,
    name: &'static str,
}

const SCALAR_NAMES: [ScalarName; 13] = [
    ScalarName { scalar: Scalar::Bool, name: "Bool" },
    ScalarName { scalar: Scalar::U8, name: "U8" },
    ScalarName { scalar: Scalar::I8, name: "I8" },
    ScalarName { scalar: Scalar::U16, name: "U16" },
    ScalarName { scalar: Scalar::I16, name: "I16" },
    ScalarName { scalar: Scalar::F16, name: "F16" },
    ScalarName { scalar: Scalar::Bf16, name: "Bf16" },
    ScalarName { scalar: Scalar::U32, name: "U32" },
    ScalarName { scalar: Scalar::I32, name: "I32" },
    ScalarName { scalar: Scalar::F32, name: "F32" },
    ScalarName { scalar: Scalar::U64, name: "U64" },
    ScalarName { scalar: Scalar::I64, name: "I64" },
    ScalarName { scalar: Scalar::F64, name: "F64" },
];

fn unsupported(name: &str, scalar: Scalar) -> PackFault {
    let kind = SCALAR_NAMES.iter().find(|entry| entry.scalar == scalar).map_or("unknown", |entry| entry.name);
    PackFault::WeightKind { name: name.to_owned(), kind: kind.to_owned() }
}

pub(crate) struct WeightWriter<'a> {
    files: &'a dyn Files,
    deadline: Deadline,
    source: &'a Path,
}

impl<'a> WeightWriter<'a> {
    pub(crate) const fn new(files: &'a dyn Files, deadline: Deadline, source: &'a Path) -> Self {
        Self { files, deadline, source }
    }

    pub(crate) fn store(&self, layout: &Layout, planned: &PlannedWeights, target: &Path) -> Result<(), PackFault> {
        let mut draft = self.files.create(target).map_err(PackFault::Unreadable)?;
        draft.append(&planned.front).map_err(PackFault::Unreadable)?;
        for entry in &planned.entries {
            let source = layout.values(self.files, self.source, &entry.recorded, self.deadline)?;
            let bytes = stored(&entry.name, &entry.recorded, planned.precision, &source)?;
            draft.append(&bytes).map_err(PackFault::Unreadable)?;
        }
        draft.seal().map_err(PackFault::Unreadable)?;
        Ok(())
    }
}

fn stored(name: &str, recorded: &Recorded, precision: Precision, bytes: &[u8]) -> Result<Vec<u8>, PackFault> {
    let wide_bytes = converted(name, recorded.scalar, bytes)?;
    if !finite(&wide_bytes) {
        return Err(PackFault::Numberless(name.to_owned()));
    }
    if !precision.is_half() {
        return Ok(wide_bytes);
    }
    halves(name, &wide_bytes)
}

fn finite(bytes: &[u8]) -> bool {
    let (chunks, _) = bytes.as_chunks::<FLOAT_PAIR>();
    chunks.iter().all(|chunk| f32::from_le_bytes(*chunk).is_finite())
}

fn halves(name: &str, bytes: &[u8]) -> Result<Vec<u8>, PackFault> {
    let (chunks, _) = bytes.as_chunks::<FLOAT_PAIR>();
    let capacity = bytes.len().checked_div(HALF_PAIR).unwrap_or(0);
    let mut out = Vec::with_capacity(capacity);
    let divisor = divisor(name);
    for chunk in chunks {
        let value = f32::from_le_bytes(*chunk);
        let bits = halved(value / divisor).ok_or_else(|| PackFault::HalfOverflow(name.to_owned()))?;
        out.extend(bits.to_le_bytes());
    }
    Ok(out)
}

fn divisor(name: &str) -> f32 {
    let base = name.strip_prefix("model.").unwrap_or(name);
    if base == EMBEDDING_WEIGHT {
        return STREAM_DIVISOR;
    }
    DIVIDED.iter().find(|divided| base.ends_with(divided.ending)).map_or(1.0, |divided| divided.by)
}

fn converted(name: &str, scalar: Scalar, bytes: &[u8]) -> Result<Vec<u8>, PackFault> {
    match scalar {
        Scalar::F32 => Ok(bytes.to_vec()),
        Scalar::Bf16 => Ok(bfloat(bytes)),
        Scalar::F16 => Ok(half(bytes)),
        Scalar::Bool
        | Scalar::U8
        | Scalar::I8
        | Scalar::U16
        | Scalar::I16
        | Scalar::U32
        | Scalar::I32
        | Scalar::U64
        | Scalar::I64
        | Scalar::F64 => Err(unsupported(name, scalar)),
    }
}

fn bfloat(bytes: &[u8]) -> Vec<u8> {
    let (pairs, _) = bytes.as_chunks::<HALF_PAIR>();
    let mut out = Vec::with_capacity(bytes.len().saturating_mul(HALF_PAIR));
    for [low, high] in pairs {
        out.extend([0, 0, *low, *high]);
    }
    out
}

fn half(bytes: &[u8]) -> Vec<u8> {
    let (pairs, _) = bytes.as_chunks::<HALF_PAIR>();
    let mut out = Vec::with_capacity(bytes.len().saturating_mul(HALF_PAIR));
    for [low, high] in pairs {
        let bits = half_bits(u16::from_le_bytes([*low, *high]));
        out.extend(f32::from_bits(bits).to_le_bytes());
    }
    out
}

fn half_bits(bits: u16) -> u32 {
    let sign = u32::from(bits & HALF_SIGN) << 16;
    let field = bits & HALF_EXPONENT;
    let mantissa = bits & HALF_MANTISSA;
    if field == 0 {
        if mantissa == 0 {
            return sign;
        }
        let (mut value, mut shifts) = (u32::from(mantissa), 0_u32);
        while value & 0x0400 == 0 {
            value = value.checked_shl(1).unwrap_or(0);
            shifts = shifts.saturating_add(1);
        }
        let exponent = 127_i32.saturating_sub(14).saturating_sub(i32::try_from(shifts).unwrap_or(0));
        let field_bits = u32::try_from(exponent).unwrap_or(0) << 23;
        return sign | field_bits | ((value & 0x03ff) << 13);
    }
    if field == HALF_EXPONENT {
        return sign | HALF_INFINITY | (u32::from(mantissa) << 13);
    }
    let exponent = i32::try_from(u32::from(field >> 10)).unwrap_or(0).saturating_sub(15).saturating_add(127);
    let field_bits = u32::try_from(exponent).unwrap_or(0) << 23;
    sign | field_bits | (u32::from(mantissa) << 13)
}
