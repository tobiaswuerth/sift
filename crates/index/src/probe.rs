use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::ops::Range;

use sift_core::num::at;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::cluster::dot;
use crate::clustered::{Cluster, centred, cluster};
use crate::residue::Aim;
use crate::scan::{Nearest, Neighbour, Sought, crowd, probes, rescored, scanned};
use crate::vectors::{MEMBER_BYTES, Vectors, code, stride};

const ENTRY_SHARE: u32 = 20;
const LEAST_ENTRIES: u32 = 1 << 12;
const LATE_LOOK: usize = 64;
const SIGN_BIT: u32 = 1 << 31;

pub fn nearest(
    io: Io<'_>,
    vectors: &Vectors,
    sought: &Sought<'_>,
    late: &mut dyn FnMut() -> bool,
) -> Result<Nearest, Failure> {
    if vectors.clustering().clusters == 0 {
        scanned(io, vectors, sought, late)
    } else {
        probed(io, vectors, sought, late)
    }
}

struct Nearby<'a> {
    score: i32,
    span: Range<u32>,
    centre: &'a [u8],
}

fn ranked<'a>(centres: &'a [u8], starts: &[u32], asked: &[u8]) -> Vec<Nearby<'a>> {
    let spans = starts.iter().zip(starts.iter().skip(1)).map(|(start, end)| *start..*end);
    let scored = centres.chunks_exact(asked.len().max(1)).zip(spans);
    let mut ranked: Vec<Nearby<'a>> =
        scored.map(|(centre, span)| Nearby { score: dot(asked, centre), span, centre }).collect();
    ranked.sort_by_key(|near| Reverse(near.score));
    ranked
}

struct Tenant {
    row: u32,
    scale: f32,
    own: f32,
}

fn tenant(record: &[u8; MEMBER_BYTES]) -> Tenant {
    let mut fours = record.as_chunks::<4>().0.iter().copied();
    let row = fours.next().map_or(0, u32::from_le_bytes);
    let scale = fours.next().map_or(0.0, f32::from_le_bytes);
    let own = fours.next().map_or(0.0, f32::from_le_bytes);
    Tenant { row, scale, own }
}

const fn nearness(score: f32) -> u32 {
    let bits = score.to_bits();
    if score.is_sign_negative() { !bits } else { bits | SIGN_BIT }
}

struct Gathering {
    closest: BinaryHeap<Neighbour>,
    read: u32,
    passing: usize,
}

struct Hunt<'a> {
    vectors: &'a Vectors,
    sought: &'a Sought<'a>,
    aim: Aim,
    each: usize,
    probes: usize,
}

impl Hunt<'_> {
    fn take(&self, gathering: &mut Gathering, near: &Nearby<'_>, held: &Cluster) {
        let centre = self.aim.centre(near.centre);
        let records = held.members.as_chunks::<MEMBER_BYTES>().0.iter().zip(held.signs.chunks_exact(self.each));
        for (record, signs) in records {
            let Tenant { row, scale, own } = tenant(record);
            gathering.read = gathering.read.saturating_add(1);
            if self.sought.barred.contains(self.vectors.first().saturating_add(row)) {
                continue;
            }
            let estimate = scale.mul_add(self.aim.along(signs), centre) / own.max(f32::MIN_POSITIVE);
            crowd(&mut gathering.closest, self.probes, Neighbour { distance: !nearness(estimate), local: row });
            gathering.passing = gathering.passing.saturating_add(1);
        }
    }
}

fn probed(
    io: Io<'_>,
    vectors: &Vectors,
    sought: &Sought<'_>,
    late: &mut dyn FnMut() -> bool,
) -> Result<Nearest, Failure> {
    let centred = centred(io, vectors)?;
    let asked: Vec<u8> = code(sought.query).into_iter().map(i8::cast_unsigned).collect();
    let short = vectors.clustering().short;
    let aim = Aim::new(sought.query, at(short));
    let hunt = Hunt { vectors, sought, aim, each: stride(short).max(1), probes: probes(sought.keep) };
    let budget = (vectors.rows() / ENTRY_SHARE).max(LEAST_ENTRIES);
    let mut gathering = Gathering { closest: BinaryHeap::new(), read: 0, passing: 0 };
    let mut whole = true;
    for (number, near) in ranked(&centred.centres, &centred.starts, &asked).iter().enumerate() {
        if gathering.read >= budget && gathering.passing >= hunt.probes {
            break;
        }
        if number.is_multiple_of(LATE_LOOK) && late() {
            whole = false;
            break;
        }
        hunt.take(&mut gathering, near, &cluster(io, vectors, &near.span)?);
    }
    Ok(Nearest { found: rescored(io, vectors, sought, gathering.closest)?, whole })
}
