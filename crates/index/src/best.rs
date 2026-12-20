use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BinaryHeap};

use sift_core::num::{thin, wide};
use sift_core::rows::RowSet;
use sift_core::score::weighed;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::rows::RANGE;
use crate::words::{InRange, List, RangeHead, Survey};

type RangeReader<'a> = dyn FnMut(&List, &RangeHead) -> Result<Vec<InRange>, Failure> + 'a;

pub struct Wanted {
    pub list: List,
    pub rarity: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Found {
    pub row: u32,
    pub score: f64,
}

pub struct Best {
    pub found: Vec<Found>,
    pub whole: bool,
}

pub struct Seeking<'a> {
    pub io: Io<'a>,
    pub survey: &'a Survey,
}

#[derive(Clone, Copy, PartialEq)]
struct Reach {
    bound: f64,
    range: u32,
}

impl Ord for Reach {
    fn cmp(&self, other: &Self) -> Ordering {
        self.bound.total_cmp(&other.bound).then_with(|| other.range.cmp(&self.range))
    }
}

impl PartialOrd for Reach {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Eq for Reach {}

struct Picking<'a, F> {
    wanted: &'a [Wanted],
    barred: &'a RowSet,
    most: usize,
    late: &'a mut dyn FnMut() -> bool,
    read: F,
    survey: Option<&'a Survey>,
}

pub fn best(wanted: &[Wanted], barred: &RowSet, most: usize, late: &mut dyn FnMut() -> bool) -> Best {
    let read = |list: &List, head: &RangeHead| Ok(list.hits(head).collect());
    let mut picking = Picking { wanted, barred, most, late, read, survey: None };
    best_core(&mut picking).unwrap_or(Best { found: Vec::new(), whole: false })
}

pub fn best_read(
    seeking: &Seeking<'_>,
    wanted: &[Wanted],
    barred: &RowSet,
    most: usize,
    late: &mut dyn FnMut() -> bool,
) -> Result<Best, Failure> {
    let read = |list: &List, head: &RangeHead| list.range(seeking.io, head, seeking.survey);
    let mut picking = Picking { wanted, barred, most, late, read, survey: Some(seeking.survey) };
    best_core(&mut picking)
}

fn best_core<F>(picking: &mut Picking<'_, F>) -> Result<Best, Failure>
where
    F: FnMut(&List, &RangeHead) -> Result<Vec<InRange>, Failure>,
{
    let limit = picking.barred.rows().div_ceil(RANGE);
    let bounds = bounds_of(picking.wanted, limit);
    if let Some(survey) = picking.survey {
        survey.add_ranges(wide(bounds.len()));
    }
    let reachable = bounds.into_iter().filter(|(_, bound)| *bound > 0.0);
    let mut order: BinaryHeap<Reach> = reachable.map(|(range, bound)| Reach { bound, range }).collect();
    let mut top: BinaryHeap<(Reverse<u64>, u32)> = BinaryHeap::new();
    let mut whole = true;
    while let Some(Reach { bound, range }) = order.pop() {
        if top.len() >= picking.most && top.peek().is_none_or(|(Reverse(worst), _)| bound.to_bits() < *worst) {
            break;
        }
        if (picking.late)() {
            whole = false;
            break;
        }
        let scored = match scored_range(picking.wanted, range, &mut picking.read, picking.survey) {
            Ok(found) => found,
            Err(Failure::Late(_)) => {
                whole = false;
                break;
            }
            Err(failure) => return Err(failure),
        };
        for found in scored.into_iter().filter(|found| !picking.barred.contains(found.row)) {
            top.push((Reverse(found.score.to_bits()), found.row));
            if top.len() > picking.most {
                top.pop();
            }
        }
    }
    let ranked = top.into_sorted_vec().into_iter();
    Ok(Best { found: ranked.map(|(Reverse(score), row)| Found { row, score: f64::from_bits(score) }).collect(), whole })
}

fn bounds_of(wanted: &[Wanted], limit: u32) -> BTreeMap<u32, f64> {
    let mut bounds: BTreeMap<u32, f64> = BTreeMap::new();
    for term in wanted {
        for head in &term.list.heads {
            if head.range < limit {
                let bound = bounds.entry(head.range).or_insert(0.0);
                *bound += weighed(term.rarity, head.most);
            }
        }
    }
    bounds
}

fn scored_range(
    wanted: &[Wanted],
    range: u32,
    read: &mut RangeReader<'_>,
    survey: Option<&Survey>,
) -> Result<Vec<Found>, Failure> {
    let mut sums = [0.0_f64; 128];
    let mut seen = [false; 128];
    let mut counted = 0_u64;
    for term in wanted {
        let place = term.list.heads.partition_point(|head| head.range < range);
        let Some(head) = term.list.heads.get(place).filter(|head| head.range == range) else { continue };
        for hit in read(&term.list, head)? {
            let slot = usize::from(hit.offset);
            if let Some((sum, seen)) = sums.get_mut(slot).zip(seen.get_mut(slot)) {
                *sum += weighed(term.rarity, hit.impact);
                *seen = true;
                counted = counted.saturating_add(1);
            }
        }
    }
    if let Some(survey) = survey {
        survey.note_score(counted);
    }
    let held = sums.iter().zip(seen).enumerate().filter(|(_, (_, seen))| *seen);
    let found = held.map(|(offset, (score, _))| Found {
        row: range.saturating_mul(RANGE).saturating_add(thin(offset)),
        score: *score,
    });
    Ok(found.collect())
}
