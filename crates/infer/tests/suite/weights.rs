use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::num::wide;
use sift_core::time::{Clock, Deadline};
use sift_model::weights::{Layout, Scalar};
use sift_store::disk::Disk;
use sift_testkit::clock::Still;

const OPEN_WAIT: Duration = Duration::from_secs(30);
const HEADER_LENGTH_BYTES: usize = 8;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Half {
    Bf16,
    F16,
}

pub(crate) struct Tensor {
    pub(crate) sides: Vec<u64>,
    pub(crate) values: Vec<f32>,
}

pub(crate) struct Halved {
    pub(crate) sides: Vec<u64>,
    pub(crate) values: Vec<u16>,
}

fn opened(path: &Path) -> Result<(Disk, Deadline, Layout), Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), OPEN_WAIT);
    let files = Disk::from(Arc::clone(&clock));
    let layout = Layout::read(&files, path, deadline)?;
    Ok((files, deadline, layout))
}

pub(crate) fn read(path: &Path) -> Result<BTreeMap<String, Tensor>, Box<dyn Error>> {
    let (files, deadline, layout) = opened(path)?;
    let mut held = BTreeMap::new();
    for recorded in layout.tensors() {
        if recorded.scalar != Scalar::F32 {
            return Err(format!("the weight `{}` is not F32", recorded.name).into());
        }
        let bytes = layout.values(&files, path, recorded, deadline)?;
        let values = bytes.as_chunks::<4>().0.iter().map(|chunk| f32::from_le_bytes(*chunk)).collect();
        held.insert(recorded.name.clone(), Tensor { sides: recorded.shape.clone(), values });
    }
    Ok(held)
}

pub(crate) fn read_half(path: &Path) -> Result<BTreeMap<String, Halved>, Box<dyn Error>> {
    let (files, deadline, layout) = opened(path)?;
    let mut held = BTreeMap::new();
    for recorded in layout.tensors() {
        if recorded.scalar != Scalar::F16 {
            return Err(format!("the weight `{}` is not F16", recorded.name).into());
        }
        let bytes = layout.values(&files, path, recorded, deadline)?;
        let values = bytes.as_chunks::<2>().0.iter().map(|chunk| u16::from_le_bytes(*chunk)).collect();
        held.insert(recorded.name.clone(), Halved { sides: recorded.shape.clone(), values });
    }
    Ok(held)
}

const fn bf16_bytes(value: f32) -> [u8; 2] {
    let bits = value.to_bits().to_le_bytes();
    [bits[2], bits[3]]
}

pub(crate) fn f16_bytes(value: f32) -> Result<[u8; 2], Box<dyn Error>> {
    let bits = value.to_bits();
    let sign = u16::try_from((bits >> 16) & 0x8000)?;
    let exponent = i32::try_from((bits >> 23) & 0xff)?.checked_sub(112).ok_or("an exponent")?;
    let mantissa = u16::try_from((bits >> 13) & 0x3ff)?;
    let placed = if exponent <= 0 {
        0
    } else if exponent >= 0x1f {
        0x7c00
    } else {
        u16::try_from(exponent)?.checked_shl(10).ok_or("a shift")?
    };
    Ok((sign | placed | mantissa).to_le_bytes())
}

fn encoded(value: f32, half: Option<Half>) -> Result<Vec<u8>, Box<dyn Error>> {
    match half {
        None => Ok(value.to_le_bytes().to_vec()),
        Some(Half::Bf16) => Ok(bf16_bytes(value).to_vec()),
        Some(Half::F16) => Ok(f16_bytes(value)?.to_vec()),
    }
}

pub(crate) fn save(path: &Path, held: &BTreeMap<String, Tensor>, half: Option<Half>) -> Result<(), Box<dyn Error>> {
    let spelling = match half {
        None => "F32",
        Some(Half::Bf16) => "BF16",
        Some(Half::F16) => "F16",
    };
    let mut header = String::from("{");
    let mut offset = 0_u64;
    let mut data = Vec::new();
    for (place, (name, tensor)) in held.iter().enumerate() {
        let mut encoded_values = Vec::new();
        for value in &tensor.values {
            encoded_values.extend(encoded(*value, half)?);
        }
        let end = offset.checked_add(wide(encoded_values.len())).ok_or("a weights file beyond 64 bits")?;
        if place > 0 {
            header.push(',');
        }
        let sides: Vec<String> = tensor.sides.iter().map(ToString::to_string).collect();
        write!(
            &mut header,
            "\"{name}\":{{\"dtype\":\"{spelling}\",\"shape\":[{}],\"data_offsets\":[{offset},{end}]}}",
            sides.join(",")
        )?;
        data.extend(encoded_values);
        offset = end;
    }
    header.push('}');
    let header = header.into_bytes();
    let mut bytes = Vec::with_capacity(HEADER_LENGTH_BYTES.saturating_add(header.len()).saturating_add(data.len()));
    bytes.extend(wide(header.len()).to_le_bytes());
    bytes.extend(&header);
    bytes.extend(&data);
    std::fs::write(path, bytes)?;
    Ok(())
}
