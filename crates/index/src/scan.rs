use std::collections::BinaryHeap;

use sift_core::num::thin;
use sift_core::rows::RowSet;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::vectors::{Vectors, alike, bits};

const STEP: u32 = 1 << 13;
const WIDEN: usize = 8;
const LEAST: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Near {
    pub row: u32,
    pub score: f32,
}

pub struct Nearest {
    pub found: Vec<Near>,
    pub whole: bool,
}

pub fn nearest(
    io: Io<'_>,
    vectors: &Vectors,
    query: &[f32],
    (keep, barred): (usize, &RowSet),
    late: &mut dyn FnMut() -> bool,
) -> Result<Nearest, Failure> {
    let signs = bits(query);
    let probes = (keep * WIDEN).max(LEAST);
    let mut closest: BinaryHeap<(u32, u32)> = BinaryHeap::new();
    let mut whole = true;
    let mut from = 0;
    while from < vectors.rows {
        if late() {
            whole = false;
            break;
        }
        let until = vectors.rows.min(from + STEP);
        let block = vectors.bits(io, from..until)?;
        for (place, row) in block.chunks(vectors.stride()).enumerate() {
            let local = from + thin(place);
            if !barred.contains(vectors.first + local) {
                closest.push((apart(row, &signs), local));
                if closest.len() > probes {
                    closest.pop();
                }
            }
        }
        from = until;
    }
    let mut found = Vec::with_capacity(closest.len());
    for (_, local) in closest {
        let score = alike(query, &vectors.code(io, local)?);
        found.push(Near { row: vectors.first + local, score });
    }
    found.sort_by(|one, other| other.score.total_cmp(&one.score).then(one.row.cmp(&other.row)));
    found.truncate(keep);
    Ok(Nearest { found, whole })
}

fn apart(one: &[u8], other: &[u8]) -> u32 {
    let (wide, rest) = one.as_chunks::<8>();
    let (wide_other, rest_other) = other.as_chunks::<8>();
    let words = wide.iter().zip(wide_other);
    let far: u32 = words.map(|(a, b)| (u64::from_le_bytes(*a) ^ u64::from_le_bytes(*b)).count_ones()).sum();
    far + rest.iter().zip(rest_other).map(|(a, b)| (a ^ b).count_ones()).sum::<u32>()
}

#[must_use]
pub fn covered(parts: &[std::sync::Arc<Vectors>]) -> u32 {
    parts.iter().map(|part| part.first + part.rows).max().unwrap_or(0)
}
