use std::collections::BinaryHeap;

use sift_core::num::thin;
use sift_core::rows::RowSet;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::vectors::{Vectors, alike, bits};

const SCAN_STEP: u32 = 1 << 13;
const WIDEN: usize = 8;
const LEAST_PROBES: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Near {
    pub row: u32,
    pub score: f32,
}

pub struct Nearest {
    pub found: Vec<Near>,
    pub whole: bool,
}

pub struct Sought<'a> {
    pub query: &'a [f32],
    pub keep: usize,
    pub barred: &'a RowSet,
}

pub fn nearest(
    io: Io<'_>,
    vectors: &Vectors,
    sought: &Sought<'_>,
    late: &mut dyn FnMut() -> bool,
) -> Result<Nearest, Failure> {
    let Sought { query, keep, barred } = *sought;
    let signs = bits(query);
    let probes = keep.saturating_mul(WIDEN).max(LEAST_PROBES);
    let mut closest: BinaryHeap<Neighbour> = BinaryHeap::new();
    let mut whole = true;
    let mut from = 0;
    while from < vectors.rows() {
        if late() {
            whole = false;
            break;
        }
        let until = vectors.rows().min(from.saturating_add(SCAN_STEP));
        let block = vectors.bits(io, from..until)?;
        for (place, row) in block.chunks(vectors.stride()).enumerate() {
            let local = from.saturating_add(thin(place));
            if !barred.contains(vectors.first().saturating_add(local)) {
                crowd(&mut closest, probes, Neighbour { distance: apart(row, &signs), local });
            }
        }
        from = until;
    }
    let mut found = Vec::with_capacity(closest.len());
    for Neighbour { local, .. } in closest {
        let score = alike(query, &vectors.code(io, local)?);
        found.push(Near { row: vectors.first().saturating_add(local), score });
    }
    found.sort_by(|one, other| other.score.total_cmp(&one.score).then(one.row.cmp(&other.row)));
    found.truncate(keep);
    Ok(Nearest { found, whole })
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Neighbour {
    distance: u32,
    local: u32,
}

fn crowd(closest: &mut BinaryHeap<Neighbour>, probes: usize, candidate: Neighbour) {
    closest.push(candidate);
    if closest.len() > probes {
        closest.pop();
    }
}

fn apart(one: &[u8], other: &[u8]) -> u32 {
    let (wide, rest) = one.as_chunks::<8>();
    let (wide_other, rest_other) = other.as_chunks::<8>();
    let words = wide.iter().zip(wide_other);
    let far: u32 =
        words.map(|(left, right)| (u64::from_le_bytes(*left) ^ u64::from_le_bytes(*right)).count_ones()).sum();
    far.saturating_add(rest.iter().zip(rest_other).map(|(left, right)| (left ^ right).count_ones()).sum::<u32>())
}

#[must_use]
pub fn covered(parts: &[std::sync::Arc<Vectors>]) -> u32 {
    parts.iter().map(|part| part.first().saturating_add(part.rows())).max().unwrap_or(0)
}
