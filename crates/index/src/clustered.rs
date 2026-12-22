use std::ops::Range;
use std::sync::Arc;

use sift_core::num::wide;
use sift_store::failure::Failure;
use sift_store::files::Io;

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
    if let Some(held) = vectors.centred.get() {
        return Ok(Arc::clone(held));
    }
    let centres = vectors.container.whole(io, "centres")?;
    let listed = vectors.container.whole(io, "starts")?;
    let starts: Vec<u32> = listed.as_chunks::<4>().0.iter().map(|four| u32::from_le_bytes(*four)).collect();
    if starts.first() != Some(&0) || starts.last() != Some(&vectors.rows()) || !starts.is_sorted() {
        return Err(vectors.container.damaged());
    }
    Ok(Arc::clone(vectors.centred.get_or_init(|| Arc::new(Centred { centres, starts }))))
}

pub(crate) struct Cluster {
    pub(crate) members: Vec<u8>,
    pub(crate) signs: Vec<u8>,
}

pub(crate) fn cluster(io: Io<'_>, vectors: &Vectors, span: &Range<u32>) -> Result<Cluster, Failure> {
    let each = wide(stride(vectors.clustering().short));
    let (from, until) = (u64::from(span.start), u64::from(span.end));
    let record = wide(MEMBER_BYTES);
    let members = vectors.container.read(io, "members", from.saturating_mul(record)..until.saturating_mul(record))?;
    let signs = vectors.container.read(io, "signs", from.saturating_mul(each)..until.saturating_mul(each))?;
    Ok(Cluster { members, signs })
}
