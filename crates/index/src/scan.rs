use std::collections::BinaryHeap;
use std::ops::Range;

use sift_core::num::at;
use sift_core::rows::{RowSet, absent};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::blanks::blank;
use crate::vectors::{Vectors, alike, bits, stride};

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

#[must_use]
pub fn probes(keep: usize) -> usize {
    keep.saturating_mul(WIDEN).max(LEAST_PROBES)
}

struct Skim<'a> {
    io: Io<'a>,
    vectors: &'a Vectors,
    barred: &'a RowSet,
    signs: Vec<u8>,
    probes: usize,
}

impl Skim<'_> {
    fn take(&self, closest: &mut BinaryHeap<Neighbour>, locals: Range<u32>) -> Result<(), Failure> {
        let vectors = self.vectors;
        let block = vectors.bits(self.io, locals.clone())?;
        let mut unsigned = Vec::new();
        for (local, row) in locals.zip(block.chunks(stride(vectors.width()))) {
            if self.barred.contains(vectors.first().saturating_add(local)) {
                continue;
            }
            if blank(row) {
                unsigned.push(local);
            } else {
                crowd(closest, self.probes, Neighbour { distance: apart(row, &self.signs), local });
            }
        }
        let distance = self.signs.iter().map(|byte| byte.count_ones()).sum();
        let codes = vectors.codes_of(self.io, &unsigned)?;
        let paired = unsigned.into_iter().zip(codes.chunks_exact(at(vectors.width()).max(1)));
        for (local, _) in paired.filter(|(_, code)| !blank(code)) {
            crowd(closest, self.probes, Neighbour { distance, local });
        }
        Ok(())
    }
}

pub fn scanned(
    io: Io<'_>,
    vectors: &Vectors,
    sought: &Sought<'_>,
    late: &mut dyn FnMut() -> bool,
) -> Result<Nearest, Failure> {
    let Sought { query, barred, .. } = *sought;
    let skim = Skim { io, vectors, barred, signs: bits(query), probes: probes(sought.keep) };
    let mut closest: BinaryHeap<Neighbour> = BinaryHeap::new();
    let mut whole = true;
    let mut from = 0;
    while from < vectors.rows() {
        if late() {
            whole = false;
            break;
        }
        let until = vectors.rows().min(from.saturating_add(SCAN_STEP));
        skim.take(&mut closest, from..until)?;
        from = until;
    }
    let locals: Vec<u32> = closest.into_iter().map(|near| near.local).collect();
    let mut found = rescored(io, vectors, query, &locals)?;
    found.truncate(sought.keep);
    Ok(Nearest { found, whole })
}

pub fn rescored(io: Io<'_>, vectors: &Vectors, query: &[f32], locals: &[u32]) -> Result<Vec<Near>, Failure> {
    let mut order = locals.to_vec();
    order.sort_unstable();
    let codes = vectors.codes_of(io, &order)?;
    let scored = order.iter().zip(codes.chunks_exact(at(vectors.width()).max(1)));
    let near = scored.filter(|(_, code)| !blank(code)).map(|(local, code)| {
        let code: Vec<i8> = code.iter().copied().map(u8::cast_signed).collect();
        Near { row: vectors.first().saturating_add(*local), score: alike(query, &code) }
    });
    let mut found: Vec<Near> = near.collect();
    found.sort_by(|one, other| other.score.total_cmp(&one.score).then(one.row.cmp(&other.row)));
    Ok(found)
}

#[must_use]
pub fn admitted(vectors: &Vectors, barred: &RowSet) -> Vec<u32> {
    let (first, end) = (vectors.first(), vectors.end());
    let open = absent(barred).skip_while(|row| *row < first).take_while(|row| *row < end);
    open.map(|row| row.saturating_sub(first)).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Neighbour {
    pub(crate) distance: u32,
    pub(crate) local: u32,
}

pub(crate) fn crowd(closest: &mut BinaryHeap<Neighbour>, probes: usize, candidate: Neighbour) {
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
    parts.iter().map(|part| part.end()).max().unwrap_or(0)
}
