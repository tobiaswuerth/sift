use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::ops::Range;

use sift_core::num::{at, thin, wide};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::blanks::blank;
use crate::cluster::dot;
use crate::clustered::{centred, members, signs};
use crate::residue::Aim;
use crate::scan::{Neighbour, Sought, crowd};
use crate::sketch::{Hint, MOST_LIKENESS};
use crate::vectors::{Centred, MEMBER_BYTES, Vectors, code, stride};

pub const PASSING: u64 = 16_000;
const COMPARED_TIMES: u64 = 4;
pub const RESCORED: usize = 3_200;
pub const RANKED_LOT: usize = 4_096;
pub const ESTIMATED_LOT: usize = 128;
pub const RESCORED_LOT: usize = 64;
const SIGN_BIT: u32 = 1 << 31;

struct StoreSize {
    rows: u64,
    entries: u64,
}

const MEASURED: [StoreSize; 3] = [
    StoreSize { rows: 90_000, entries: 20_000 },
    StoreSize { rows: 926_000, entries: 100_000 },
    StoreSize { rows: 12_400_000, entries: 600_000 },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Nearby {
    pub score: i32,
    pub cluster: u32,
    pub rows: u32,
}

fn entries(rows: u64) -> u64 {
    let [least, ..] = &MEASURED;
    let legs = MEASURED.iter().zip(MEASURED.iter().skip(1));
    let Some((from, next)) = legs.take_while(|(from, _)| from.rows <= rows).last() else { return least.entries };
    let more = next.entries.saturating_sub(from.entries);
    let span = next.rows.saturating_sub(from.rows);
    let past = rows.saturating_sub(from.rows);
    from.entries.saturating_add(past.saturating_mul(more).checked_div(span).unwrap_or(0))
}

#[must_use]
pub fn reach(rows: u64, passing: u64) -> u64 {
    entries(rows).max(PASSING.saturating_mul(rows).checked_div(passing).unwrap_or(0))
}

#[must_use]
pub fn likely(rows: u64, entries: u64) -> Option<u64> {
    Some(entries.saturating_mul(COMPARED_TIMES)).filter(|held| *held < rows)
}

#[must_use]
pub fn even(count: usize, most: usize) -> Vec<Range<usize>> {
    let lots = count.div_ceil(most.max(1));
    let each = count.checked_div(lots).unwrap_or(0);
    let longer = count.checked_rem(lots).unwrap_or(0);
    let start = |lot: usize| lot.saturating_mul(each).saturating_add(lot.min(longer));
    (0..lots).map(|lot| start(lot)..start(lot.saturating_add(1))).collect()
}

fn foremost(
    io: Io<'_>,
    vectors: &Vectors,
    query: &[f32],
    clusters: impl Iterator<Item = u32>,
    reach: u64,
) -> Result<Vec<Nearby>, Failure> {
    let centred = centred(io, vectors)?;
    let asked: Vec<u8> = code(query).into_iter().map(i8::cast_unsigned).collect();
    let near = clusters.filter_map(|cluster| {
        let Lodge { span, centre } = lodge(&centred, at(vectors.width()), cluster)?;
        let score = (!blank(centre)).then(|| dot(&asked, centre))?;
        Some(Nearby { score, cluster, rows: span.end.saturating_sub(span.start) })
    });
    let mut ranked: Vec<Nearby> = near.collect();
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

pub fn ranked(
    io: Io<'_>,
    vectors: &Vectors,
    query: &[f32],
    clusters: &Range<usize>,
    reach: u64,
) -> Result<Vec<Nearby>, Failure> {
    foremost(io, vectors, query, thin(clusters.start)..thin(clusters.end), reach)
}

pub fn compared(
    io: Io<'_>,
    vectors: &Vectors,
    query: &[f32],
    clusters: &[u32],
    reach: u64,
) -> Result<Vec<Nearby>, Failure> {
    foremost(io, vectors, query, clusters.iter().copied(), reach)
}

pub struct Skimmed {
    hints: Vec<Hint>,
    lowest: usize,
    entries: Vec<u64>,
}

impl Skimmed {
    #[must_use]
    pub fn likeliest(&self, least: u16) -> Vec<u32> {
        self.hints.iter().filter(|hint| hint.likeness >= least).map(|hint| hint.cluster).collect()
    }
}

pub fn skimmed(io: Io<'_>, vectors: &Vectors, query: &[f32], clusters: &Range<usize>) -> Result<Skimmed, Failure> {
    let centred = centred(io, vectors)?;
    let hints = centred.sketches.hints(clusters, &centred.sketches.aim(&code(query)));
    let likenesses = || hints.iter().map(|hint| usize::from(hint.likeness));
    let lowest = likenesses().min().unwrap_or(0);
    let kinds = likenesses().max().map_or(0, |highest| highest.saturating_sub(lowest).saturating_add(1));
    let mut entries = vec![0_u64; kinds];
    for (hint, likeness) in hints.iter().zip(likenesses()) {
        let Some(held) = entries.get_mut(likeness.saturating_sub(lowest)) else { continue };
        let rows = span(&centred, hint.cluster).map_or(0, |rows| rows.len());
        *held = held.saturating_add(wide(rows));
    }
    Ok(Skimmed { hints, lowest, entries })
}

#[must_use]
pub fn least<'a>(lots: impl Iterator<Item = &'a Skimmed>, wanted: u64) -> u16 {
    let mut all = vec![0_u64; usize::from(MOST_LIKENESS).saturating_add(1)];
    for lot in lots {
        for (sum, held) in all.iter_mut().skip(lot.lowest).zip(&lot.entries) {
            *sum = sum.saturating_add(*held);
        }
    }
    let mut held = 0_u64;
    let reached = (0..=MOST_LIKENESS).zip(&all).rev().find(|(_, entries)| {
        held = held.saturating_add(**entries);
        held >= wanted
    });
    reached.map_or(0, |(likeness, _)| likeness)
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
    shared(rankings.len(), taken.into_iter().map(|head| Share { file: head.file.0, number: head.cluster }))
}

struct Share {
    file: usize,
    number: u32,
}

fn shared(files: usize, all: impl Iterator<Item = Share>) -> Vec<Vec<u32>> {
    let mut shares: Vec<Vec<u32>> = (0..files).map(|_| Vec::new()).collect();
    for share in all {
        let Some(own) = shares.get_mut(share.file) else { continue };
        own.push(share.number);
    }
    shares
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guess {
    pub nearness: u32,
    pub row: u32,
}

const LODGES_A_READ: usize = 64;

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

fn span(centred: &Centred, cluster: u32) -> Option<Range<u32>> {
    let number = at(cluster);
    Some(*centred.starts.get(number)?..*centred.starts.get(number.checked_add(1)?)?)
}

fn lodge(centred: &Centred, width: usize, cluster: u32) -> Option<Lodge<'_>> {
    let span = span(centred, cluster)?;
    let from = at(cluster).checked_mul(width)?;
    Some(Lodge { span, centre: centred.centres.get(from..from.checked_add(width)?)? })
}

struct Hunt<'a> {
    io: Io<'a>,
    vectors: &'a Vectors,
    sought: &'a Sought<'a>,
    aim: Aim,
    each: usize,
}

struct Household<'a> {
    lodge: &'a Lodge<'a>,
    tenants: Vec<Tenant>,
}

impl Hunt<'_> {
    fn open(&self, tenant: &Tenant) -> bool {
        !self.sought.barred.contains(self.vectors.first().saturating_add(tenant.row))
    }

    fn visited<'b>(&self, lodges: &'b [Lodge<'b>]) -> Result<Vec<Household<'b>>, Failure> {
        let spans: Vec<Range<u32>> = lodges.iter().map(|lodge| lodge.span.clone()).collect();
        let listed = members(self.io, self.vectors, &spans)?;
        let mut tenants = listed.as_chunks::<MEMBER_BYTES>().0.iter().map(tenant);
        let homes = lodges.iter().map(|lodge| {
            let own = tenants.by_ref().take(lodge.span.len()).collect();
            Household { lodge, tenants: own }
        });
        Ok(homes.filter(|home| home.tenants.iter().any(|tenant| self.open(tenant))).collect())
    }

    fn take(&self, closest: &mut BinaryHeap<Neighbour>, lodges: &[Lodge<'_>]) -> Result<(), Failure> {
        let homes = self.visited(lodges)?;
        let spans: Vec<Range<u32>> = homes.iter().map(|home| home.lodge.span.clone()).collect();
        let held = signs(self.io, self.vectors, &spans)?;
        let mut held = held.chunks_exact(self.each);
        for home in &homes {
            let centre = self.aim.centre(home.lodge.centre);
            for (tenant, signs) in home.tenants.iter().zip(held.by_ref()).filter(|scored| self.open(scored.0)) {
                let estimate = tenant.scale.mul_add(self.aim.along(signs), centre) / tenant.own.max(f32::MIN_POSITIVE);
                crowd(closest, self.sought.keep, Neighbour { distance: !nearness(estimate), local: tenant.row });
            }
        }
        Ok(())
    }
}

pub fn guessed(io: Io<'_>, vectors: &Vectors, sought: &Sought<'_>, clusters: &[u32]) -> Result<Vec<Guess>, Failure> {
    let centred = centred(io, vectors)?;
    let short = vectors.clustering().short;
    let hunt = Hunt { io, vectors, sought, aim: Aim::new(sought.query, at(short)), each: stride(short).max(1) };
    let mut closest = BinaryHeap::new();
    let lodges = clusters.iter().filter_map(|cluster| lodge(&centred, at(vectors.width()), *cluster));
    let lodges: Vec<Lodge<'_>> = lodges.collect();
    for near in lodges.chunks(LODGES_A_READ) {
        hunt.take(&mut closest, near)?;
    }
    Ok(closest.into_iter().map(|near| Guess { nearness: !near.distance, row: near.local }).collect())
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
    if let Some(last) = most.checked_sub(1).filter(|last| *last < all.len()) {
        all.select_nth_unstable(last);
    }
    all.truncate(most);
    all.sort_unstable();
    shared(guessed.len(), all.into_iter().map(|lead| Share { file: lead.file, number: lead.row }))
}
