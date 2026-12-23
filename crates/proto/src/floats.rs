use sift_core::num::{far, wide};
use sift_core::wire::{Damaged, Reader, Writer};

const FLOAT_BYTES: usize = 4;

pub(crate) fn write_floats(writer: &mut Writer, values: &[f32]) {
    writer.number(wide(values.len()));
    let bytes: Vec<u8> = values.iter().flat_map(|value| value.to_le_bytes()).collect();
    writer.raw(&bytes);
}

pub(crate) fn read_floats(reader: &mut Reader<'_>) -> Result<Vec<f32>, Damaged> {
    let count = far(reader.number()?);
    let bytes = reader.raw(count.checked_mul(FLOAT_BYTES).ok_or(Damaged)?)?;
    Ok(bytes.as_chunks::<FLOAT_BYTES>().0.iter().map(|chunk| f32::from_le_bytes(*chunk)).collect())
}
