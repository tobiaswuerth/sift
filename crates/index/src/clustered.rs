use std::ops::Range;
use std::sync::Arc;

use sift_core::held::locked;
use sift_core::num::{at, wide};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::sketch::Sketches;
use crate::vectors::{Centred, Extent, MEMBER_BYTES, Vectors, stride};

pub const CLUSTERED_FROM: u32 = 1 << 13;
const SHORT_BITS: u32 = 512;

#[must_use]
pub const fn clusterable(rows: u32) -> bool {
    rows >= CLUSTERED_FROM
}

#[must_use]
pub fn short(span: Extent) -> u32 {
    if span.rows == 0 { 0 } else { span.width.min(SHORT_BITS) }
}

pub(crate) fn started(sizes: &[u32]) -> Vec<u8> {
    let mut start = 0_u32;
    let mut bytes = start.to_le_bytes().to_vec();
    for size in sizes {
        start = start.saturating_add(*size);
        bytes.extend_from_slice(&start.to_le_bytes());
    }
    bytes
}

pub(crate) fn centred(io: Io<'_>, vectors: &Vectors) -> Result<Arc<Centred>, Failure> {
    let mut held = locked(&vectors.centred);
    if let Some(kept) = held.as_ref() {
        return Ok(Arc::clone(kept));
    }
    let centres = vectors.container.whole(io, "centres")?;
    let listed = vectors.container.whole(io, "starts")?;
    let starts: Vec<u32> = listed.as_chunks::<4>().0.iter().map(|four| u32::from_le_bytes(*four)).collect();
    if starts.first() != Some(&0) || starts.last() != Some(&vectors.rows()) || !starts.is_sorted() {
        return Err(vectors.container.damaged());
    }
    let sketches = Sketches::of(&centres, at(vectors.width()));
    let read = Arc::new(Centred { centres, starts, sketches });
    *held = Some(Arc::clone(&read));
    Ok(read)
}

fn stretches(spans: &[Range<u32>], each: usize) -> Vec<Range<u64>> {
    let place = |row: u32| u64::from(row).saturating_mul(wide(each));
    spans.iter().map(|span| place(span.start)..place(span.end)).collect()
}

pub(crate) fn members(io: Io<'_>, vectors: &Vectors, spans: &[Range<u32>]) -> Result<Vec<u8>, Failure> {
    vectors.container.gathered(io, "members", &stretches(spans, MEMBER_BYTES))
}

pub(crate) fn signs(io: Io<'_>, vectors: &Vectors, spans: &[Range<u32>]) -> Result<Vec<u8>, Failure> {
    vectors.container.gathered(io, "signs", &stretches(spans, stride(vectors.clustering().short)))
}
