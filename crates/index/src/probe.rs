use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::ops::Range;

use sift_core::num::at;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::cluster::dot;
use crate::clustered::{centred, members, signs};
use crate::residue::Aim;
use crate::scan::{Neighbour, Sought, crowd};
use crate::vectors::{Centred, MEMBER_BYTES, Vectors, code, stride};

pub const ENTRIES: u64 = 600_000;
pub const PASSING: u64 = 16_000;
pub const RESCORED: usize = 3_200;
const LATE_LOOK: usize = 64;
const SIGN_BIT: u32 = 1 << 31;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Nearby {
    pub score: i32,
    pub cluster: u32,
    pub rows: u32,
}

#[must_use]
pub fn reach(rows: u64, passing: u64) -> u64 {
    ENTRIES.max(PASSING.saturating_mul(rows).checked_div(passing).unwrap_or(0))
}

pub fn ranked(io: Io<'_>, vectors: &Vectors, query: &[f32], reach: u64) -> Result<Vec<Nearby>, Failure> {
    let centred = centred(io, vectors)?;
    let asked: Vec<u8> = code(query).into_iter().map(i8::cast_unsigned).collect();
    let starts = &centred.starts;
    let sizes = starts.iter().zip(starts.iter().skip(1)).map(|(start, end)| end.saturating_sub(*start));
    let scored = centred.centres.chunks_exact(at(vectors.width()).max(1)).zip(sizes).zip(0_u32..);
    let all = scored.map(|((centre, rows), cluster)| Nearby { score: dot(&asked, centre), cluster, rows });
    let mut ranked: Vec<Nearby> = all.collect();
    ranked.sort_unstable_by_key(|one| (Reverse(one.score), one.cluster));
    let mut read = 0_u64;
    let within = ranked.iter().take_while(|one| {
        let open = read < reach;
        read = read.saturating_add(u64::from(one.rows));
        open
    });
    let kept = within.count();
    ranked.truncate(kept);
    Ok(ranked)
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Head {
    score: i32,
    file: Reverse<usize>,
    place: Reverse<usize>,
    cluster: u32,
    rows: u32,
}

fn head(rankings: &[&[Nearby]], file: usize, place: usize) -> Option<Head> {
    let near = rankings.get(file)?.get(place)?;
    Some(Head { score: near.score, file: Reverse(file), place: Reverse(place), cluster: near.cluster, rows: near.rows })
}

#[must_use]
pub fn chosen(rankings: &[&[Nearby]], entries: u64) -> Vec<Vec<u32>> {
    let mut heads: BinaryHeap<Head> = (0..rankings.len()).filter_map(|file| head(rankings, file, 0)).collect();
    let mut taken: Vec<Head> = Vec::new();
    let mut read = 0_u64;
    while read < entries {
        let Some(best) = heads.pop() else { break };
        read = read.saturating_add(u64::from(best.rows));
        heads.extend(head(rankings, best.file.0, best.place.0.saturating_add(1)));
        taken.push(best);
    }
    let of = |file: usize| taken.iter().filter(move |head| head.file.0 == file).map(|head| head.cluster).collect();
    (0..rankings.len()).map(of).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guess {
    pub nearness: u32,
    pub row: u32,
}

pub struct Guessed {
    pub found: Vec<Guess>,
    pub whole: bool,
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

struct Lodge<'a> {
    span: Range<u32>,
    centre: &'a [u8],
}

fn lodge(centred: &Centred, width: usize, cluster: u32) -> Option<Lodge<'_>> {
    let number = at(cluster);
    let span = *centred.starts.get(number)?..*centred.starts.get(number.checked_add(1)?)?;
    let from = number.checked_mul(width)?;
    Some(Lodge { span, centre: centred.centres.get(from..from.checked_add(width)?)? })
}

struct Hunt<'a> {
    io: Io<'a>,
    vectors: &'a Vectors,
    sought: &'a Sought<'a>,
    aim: Aim,
    each: usize,
}

impl Hunt<'_> {
    fn take(&self, closest: &mut BinaryHeap<Neighbour>, lodge: &Lodge<'_>) -> Result<(), Failure> {
        let listed = members(self.io, self.vectors, &lodge.span)?;
        let tenants: Vec<Tenant> = listed.as_chunks::<MEMBER_BYTES>().0.iter().map(tenant).collect();
        let open = |tenant: &Tenant| !self.sought.barred.contains(self.vectors.first().saturating_add(tenant.row));
        if !tenants.iter().any(open) {
            return Ok(());
        }
        let held = signs(self.io, self.vectors, &lodge.span)?;
        let centre = self.aim.centre(lodge.centre);
        let scored = tenants.iter().zip(held.chunks_exact(self.each)).filter(|scored| open(scored.0));
        for (tenant, signs) in scored {
            let estimate = tenant.scale.mul_add(self.aim.along(signs), centre) / tenant.own.max(f32::MIN_POSITIVE);
            crowd(closest, self.sought.keep, Neighbour { distance: !nearness(estimate), local: tenant.row });
        }
        Ok(())
    }
}

pub fn guessed(
    io: Io<'_>,
    vectors: &Vectors,
    sought: &Sought<'_>,
    clusters: &[u32],
    late: &mut dyn FnMut() -> bool,
) -> Result<Guessed, Failure> {
    let centred = centred(io, vectors)?;
    let short = vectors.clustering().short;
    let hunt = Hunt { io, vectors, sought, aim: Aim::new(sought.query, at(short)), each: stride(short).max(1) };
    let mut closest = BinaryHeap::new();
    let mut whole = true;
    let lodges = clusters.iter().filter_map(|cluster| lodge(&centred, at(vectors.width()), *cluster));
    for (number, lodge) in lodges.enumerate() {
        if number.is_multiple_of(LATE_LOOK) && late() {
            whole = false;
            break;
        }
        hunt.take(&mut closest, &lodge)?;
    }
    let found = closest.into_iter().map(|near| Guess { nearness: !near.distance, row: near.local });
    Ok(Guessed { found: found.collect(), whole })
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Lead {
    nearness: Reverse<u32>,
    file: usize,
    row: u32,
}

#[must_use]
pub fn leading(guessed: &[&[Guess]], most: usize) -> Vec<Vec<u32>> {
    let numbered = guessed.iter().enumerate();
    let leads = numbered.flat_map(|(file, found)| {
        found.iter().map(move |guess| Lead { nearness: Reverse(guess.nearness), file, row: guess.row })
    });
    let mut all: Vec<Lead> = leads.collect();
    all.sort_unstable();
    all.truncate(most);
    let of = |file: usize| all.iter().filter(move |lead| lead.file == file).map(|lead| lead.row).collect();
    (0..guessed.len()).map(of).collect()
}
