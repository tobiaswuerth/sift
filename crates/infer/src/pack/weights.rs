use std::collections::BTreeSet;
use std::path::Path;

use sift_core::num::wide;
use sift_core::time::Deadline;
use sift_model::weights::{Layout, Recorded, Scalar};
use sift_store::files::Files;

use crate::pack::PackFault;
use crate::pack::text::quoted;

pub(crate) const WEIGHT_FILE: &str = "weights.safetensors";
const PACK_FLOAT_BYTES: u64 = 4;
const HALF_PAIR: usize = 2;
const HALF_SIGN: u16 = 0x8000;
const HALF_EXPONENT: u16 = 0x7c00;
const HALF_MANTISSA: u16 = 0x03ff;
const HALF_INFINITY: u32 = 0x7f80_0000;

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
}

pub(crate) fn planned(layout: &Layout, needed: &BTreeSet<String>) -> Result<PlannedWeights, PackFault> {
    let mut entries = Vec::new();
    let mut offset = 0_u64;
    let mut header = String::from("{");
    for (place, name) in needed.iter().enumerate() {
        let Some(recorded) = layout.tensor(name) else { return Err(PackFault::MissingWeight(name.clone())) };
        check_scalar(name, recorded.scalar)?;
        let length = float_length(name, &recorded.shape)?;
        let end = offset.checked_add(length).ok_or_else(|| PackFault::WeightExtent(name.clone()))?;
        if place > 0 {
            header.push(',');
        }
        push_entry(&mut header, name, &recorded.shape, offset, end);
        entries.push(WeightEntry { name: name.clone(), recorded: recorded.clone(), offset, length });
        offset = end;
    }
    header.push('}');
    let bytes = header.into_bytes();
    let header_len = wide(bytes.len());
    let start = 8_u64.checked_add(header_len).ok_or_else(|| PackFault::WeightExtent(String::from("the header")))?;
    let mut front = Vec::with_capacity(bytes.len().saturating_add(8));
    front.extend(header_len.to_le_bytes());
    front.extend(bytes);
    Ok(PlannedWeights { start, front, entries })
}

fn push_entry(header: &mut String, name: &str, shape: &[u64], from: u64, to: u64) {
    header.push_str(&quoted(name));
    header.push_str(":{\"dtype\":\"F32\",\"shape\":[");
    let sides: Vec<String> = shape.iter().map(ToString::to_string).collect();
    header.push_str(&sides.join(","));
    header.push_str("],\"data_offsets\":[");
    header.push_str(&from.to_string());
    header.push(',');
    header.push_str(&to.to_string());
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

fn check_scalar(name: &str, scalar: Scalar) -> Result<(), PackFault> {
    if matches!(scalar, Scalar::F32 | Scalar::F16 | Scalar::Bf16) {
        return Ok(());
    }
    Err(unsupported(name, scalar))
}

fn float_length(name: &str, shape: &[u64]) -> Result<u64, PackFault> {
    let elements = shape
        .iter()
        .try_fold(1_u64, |total, side| total.checked_mul(*side))
        .ok_or_else(|| PackFault::WeightExtent(name.to_owned()))?;
    elements.checked_mul(PACK_FLOAT_BYTES).ok_or_else(|| PackFault::WeightExtent(name.to_owned()))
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

    pub(crate) fn store(&self, layout: &Layout, planned: &PlannedWeights, targets: &[&Path]) -> Result<(), PackFault> {
        let mut drafts = Vec::new();
        for target in targets {
            let mut draft = self.files.create(target).map_err(PackFault::Unreadable)?;
            draft.append(&planned.front).map_err(PackFault::Unreadable)?;
            drafts.push(draft);
        }
        for entry in &planned.entries {
            let source = layout.values(self.files, self.source, &entry.recorded, self.deadline)?;
            let bytes = converted(&entry.name, entry.recorded.scalar, &source)?;
            if wide(bytes.len()) != entry.length {
                let (expected, found) = (entry.length, wide(bytes.len()));
                return Err(PackFault::WeightSize { name: entry.name.clone(), expected, found });
            }
            for draft in &mut drafts {
                draft.append(&bytes).map_err(PackFault::Unreadable)?;
            }
        }
        for draft in drafts {
            draft.seal().map_err(PackFault::Unreadable)?;
        }
        Ok(())
    }
}

fn converted(name: &str, scalar: Scalar, bytes: &[u8]) -> Result<Vec<u8>, PackFault> {
    match scalar {
        Scalar::F32 => Ok(bytes.to_vec()),
        Scalar::Bf16 => bfloat(name, bytes),
        Scalar::F16 => half(name, bytes),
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

fn bfloat(name: &str, bytes: &[u8]) -> Result<Vec<u8>, PackFault> {
    let (pairs, _) = bytes.as_chunks::<HALF_PAIR>();
    let mut out = Vec::with_capacity(bytes.len().saturating_mul(HALF_PAIR));
    for [low, high] in pairs {
        out.extend([0, 0, *low, *high]);
    }
    if pairs.len().saturating_mul(HALF_PAIR) != bytes.len() {
        return Err(PackFault::WeightExtent(name.to_owned()));
    }
    Ok(out)
}

fn half(name: &str, bytes: &[u8]) -> Result<Vec<u8>, PackFault> {
    let (pairs, _) = bytes.as_chunks::<HALF_PAIR>();
    let mut out = Vec::with_capacity(bytes.len().saturating_mul(HALF_PAIR));
    for [low, high] in pairs {
        let bits = half_bits(u16::from_le_bytes([*low, *high]));
        out.extend(f32::from_bits(bits).to_le_bytes());
    }
    if pairs.len().saturating_mul(HALF_PAIR) != bytes.len() {
        return Err(PackFault::WeightExtent(name.to_owned()));
    }
    Ok(out)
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
