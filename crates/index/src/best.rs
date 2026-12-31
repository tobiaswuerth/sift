use std::borrow::Cow;
use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;
use std::ops::Range;

use sift_core::num::{at, thin, wide};
use sift_core::rows::{RowSet, complement, occupied};
use sift_core::score::weighed;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::range_sums::{Hits, RangeSums, TermWeight};
use crate::rows::RANGE;
use crate::words::{List, RangeHead, Survey};

const SEEDED: usize = 64;
const WINDOW_RANGES: usize = 32;
const STRETCH: usize = 64 << 10;
const GAP: usize = 4 << 10;
const UNREACHED: f64 = -0.0;
const SHUT: f64 = f64::NEG_INFINITY;

pub struct Wanted {
    pub list: List,
    pub rarity: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Found {
    pub row: u32,
    pub score: f64,
}

pub struct Seeking<'a> {
    pub io: Io<'a>,
    pub survey: &'a Survey,
}

#[derive(Clone, Copy)]
struct Reach {
    bound: f64,
    range: u32,
}

fn falling(left: &Reach, right: &Reach) -> Ordering {
    right.bound.total_cmp(&left.bound).then_with(|| left.range.cmp(&right.range))
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Entrant {
    score: Reverse<u64>,
    row: u32,
}

struct Top {
    held: BinaryHeap<Entrant>,
    most: usize,
    floor: f64,
}

impl Top {
    fn offer(&mut self, row: u32, score: f64) {
        let offered = Entrant { score: Reverse(score.to_bits()), row };
        if self.held.len() < self.most {
            self.held.push(offered);
        } else if let Some(mut worst) = self.held.peek_mut().filter(|worst| offered < **worst) {
            *worst = offered;
        }
        if let Some(worst) = self.held.peek().filter(|_| self.held.len() >= self.most) {
            self.floor = f64::from_bits(worst.score.0);
        }
    }
}

struct Followed<'a> {
    list: &'a List,
    rarity: f64,
    next: usize,
    held: Cow<'a, [u8]>,
    from: usize,
}

impl<'a> Followed<'a> {
    fn of(term: &'a Wanted) -> Self {
        Followed { list: &term.list, rarity: term.rarity, next: 0, held: Cow::Borrowed(&term.list.bytes), from: 0 }
    }

    fn enter(&mut self, first: u32) {
        let ahead = self.list.heads.get(self.next..).unwrap_or_default();
        let most = ahead.first().map_or(0, |head| at(first.saturating_sub(head.range)));
        let near = ahead.get(..most).unwrap_or(ahead);
        self.next = self.next.saturating_add(near.partition_point(|head| head.range < first));
    }

    fn read(&mut self, head: &RangeHead, ranking: &Ranking<'_>, most: usize) -> Result<Hits<'_>, Failure> {
        let span = head.span();
        if self.within(&span).is_none() {
            let stretch = self.stretch(most, &|range| ranking.open(range).is_some());
            let read = self.list.stretch(ranking.seeking.io, &stretch, ranking.seeking.survey)?;
            (self.held, self.from) = (Cow::Owned(read.unwrap_or_default()), stretch.start);
        }
        Ok(self.within(&span).unwrap_or_default().as_chunks::<2>().0)
    }

    fn within(&self, span: &Range<usize>) -> Option<&[u8]> {
        let start = span.start.checked_sub(self.from)?;
        let end = span.end.checked_sub(self.from)?;
        self.held.get(start..end)
    }

    fn stretch(&self, most: usize, wanted: &dyn Fn(u32) -> bool) -> Range<usize> {
        let mut spans = self.list.heads.iter().skip(self.next).map(|head| (head.range, head.span()));
        let Some((_, first)) = spans.next() else { return 0..0 };
        let mut end = first.end;
        for (range, span) in spans {
            let far = span.end.saturating_sub(first.start) > most;
            if far || span.start.saturating_sub(end) > GAP {
                break;
            }
            if wanted(range) {
                end = span.end;
            }
        }
        first.start..end
    }
}

struct Ranking<'a> {
    seeking: &'a Seeking<'a>,
    barred: &'a RowSet,
    bounds: Vec<f64>,
    top: Top,
}

pub fn best_read(
    seeking: &Seeking<'_>,
    wanted: &[Wanted],
    barred: &RowSet,
    most: usize,
) -> Result<Vec<Found>, Failure> {
    let rarest_first = rarest_first(wanted);
    let bounds = bounds_of(&rarest_first, barred);
    seeking.survey.add_ranges(wide(bounds.iter().filter(|bound| bound.is_sign_positive()).count()));
    if most == 0 {
        return Ok(Vec::new());
    }
    let mut window: Vec<RangeSums> = std::iter::repeat_with(RangeSums::closed).take(WINDOW_RANGES).collect();
    let mut ranking = Ranking { seeking, barred, bounds, top: Top { held: BinaryHeap::new(), most, floor: 0.0 } };
    ranking.seed(&rarest_first, &mut window)?;
    ranking.sweep(&rarest_first, &mut window)?;
    seeking.survey.note_score(window.iter().map(RangeSums::added).sum());
    let ranked = ranking.top.held.into_sorted_vec().into_iter();
    Ok(ranked.map(|kept| Found { row: kept.row, score: f64::from_bits(kept.score.0) }).collect())
}

fn rarest_first(wanted: &[Wanted]) -> Vec<&Wanted> {
    let mut ordered: Vec<&Wanted> = wanted.iter().collect();
    ordered.sort_by(|left, right| right.rarity.total_cmp(&left.rarity));
    ordered
}

fn bounds_of(rarest_first: &[&Wanted], barred: &RowSet) -> Vec<f64> {
    let mut bounds = vec![UNREACHED; at(barred.rows().div_ceil(RANGE))];
    for term in rarest_first {
        for head in &term.list.heads {
            if let Some(bound) = bounds.get_mut(at(head.range)) {
                *bound += weighed(term.rarity, head.most);
            }
        }
    }
    let open = complement(barred);
    for (range, bound) in (0_u32..).zip(&mut bounds) {
        let first = range.saturating_mul(RANGE);
        if !occupied(&open, first..first.saturating_add(RANGE)) {
            *bound = SHUT;
        }
    }
    bounds
}

fn seeded(bounds: &[f64]) -> Vec<Reach> {
    let reachable = (0_u32..).zip(bounds).filter(|(_, bound)| **bound > 0.0);
    let mut order: Vec<Reach> = reachable.map(|(range, bound)| Reach { bound: *bound, range }).collect();
    let first = order.len().min(SEEDED);
    if first < order.len() {
        order.select_nth_unstable_by(first, falling);
    }
    order.truncate(first);
    order.sort_unstable_by(falling);
    order
}

impl Ranking<'_> {
    fn open(&self, range: u32) -> Option<f64> {
        self.bounds.get(at(range)).copied().filter(|bound| *bound > 0.0 && *bound >= self.top.floor)
    }

    fn seed(&mut self, rarest_first: &[&Wanted], window: &mut [RangeSums]) -> Result<(), Failure> {
        let Some(alone) = window.get_mut(..1) else { return Ok(()) };
        for Reach { range, .. } in seeded(&self.bounds) {
            let mut followed: Vec<Followed<'_>> = rarest_first.iter().map(|term| Followed::of(term)).collect();
            self.rank(&mut followed, alone, range, 0)?;
            let Some(bound) = self.bounds.get_mut(at(range)) else { continue };
            *bound = SHUT;
        }
        Ok(())
    }

    fn sweep(&mut self, rarest_first: &[&Wanted], window: &mut [RangeSums]) -> Result<(), Failure> {
        let mut followed: Vec<Followed<'_>> = rarest_first.iter().map(|term| Followed::of(term)).collect();
        for first in (0..thin(self.bounds.len())).step_by(WINDOW_RANGES) {
            self.rank(&mut followed, window, first, STRETCH)?;
        }
        Ok(())
    }

    fn rank(
        &mut self,
        followed: &mut [Followed<'_>],
        window: &mut [RangeSums],
        first: u32,
        ahead: usize,
    ) -> Result<(), Failure> {
        for (range, sums) in (first..).zip(&mut *window) {
            if let Some(bound) = self.open(range) {
                sums.begin(bound);
            }
        }
        if !window.iter().any(RangeSums::is_open) {
            return Ok(());
        }
        for term in followed {
            self.add(term, window, first, ahead)?;
        }
        for (range, sums) in (first..).zip(window).filter(|(_, sums)| sums.is_open()) {
            self.settle(range, sums);
        }
        Ok(())
    }

    fn add(&self, term: &mut Followed<'_>, window: &mut [RangeSums], first: u32, ahead: usize) -> Result<(), Failure> {
        let (list, rarity) = (term.list, term.rarity);
        term.enter(first);
        while let Some(head) = list.heads.get(term.next) {
            let Some(sums) = window.get_mut(at(head.range.saturating_sub(first))) else { break };
            if sums.is_open() && sums.reaches(self.top.floor, head.entries()) {
                let hits = term.read(head, self, ahead)?;
                list.rising(hits)?;
                let shown = sums.add(hits, TermWeight { rarity, most: head.most }, self.top.floor);
                list.sound(head, shown)?;
            }
            term.next = term.next.saturating_add(1);
        }
        Ok(())
    }

    fn settle(&mut self, range: u32, sums: &mut RangeSums) {
        let first = range.saturating_mul(RANGE);
        for found in sums.settled(self.top.floor) {
            let row = first.saturating_add(u32::from(found.offset));
            if !self.barred.contains(row) {
                self.top.offer(row, found.sum);
            }
        }
        sums.close();
    }
}
