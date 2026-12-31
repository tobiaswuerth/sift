use std::cmp::{Ordering, Reverse};

use sift_core::num::{at, thin, wide};
use sift_core::rows::{RowSet, complement, occupied};
use sift_core::score::weighed;
use sift_store::container::Loan;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::bar::Bar;
use crate::leaders::Leaders;
use crate::range_sums::{Hits, RangeSums, TermWeight};
use crate::rows::RANGE;
use crate::words::{List, RangeHead, Survey};

const SEEDED: usize = 64;
const WINDOW_RANGES: usize = 32;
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

struct Followed<'a> {
    list: &'a List,
    rarity: f64,
    next: usize,
    loan: Option<Loan>,
    read: u64,
}

impl<'a> Followed<'a> {
    const fn of(term: &'a Wanted) -> Self {
        Followed { list: &term.list, rarity: term.rarity, next: 0, loan: None, read: 0 }
    }

    fn enter(&mut self, first: u32) {
        let ahead = self.list.heads.get(self.next..).unwrap_or_default();
        let most = ahead.first().map_or(0, |head| at(first.saturating_sub(head.range)));
        let near = ahead.get(..most).unwrap_or(ahead);
        self.next = self.next.saturating_add(near.partition_point(|head| head.range < first));
    }

    fn read(&mut self, head: &RangeHead, seeking: &Seeking<'_>) -> Result<Hits<'_>, Failure> {
        let span = head.span();
        if self.list.within(self.loan.as_ref(), &span).is_none() {
            self.loan = self.list.lend(seeking.io, &span, seeking.survey)?;
        }
        if self.loan.is_some() {
            self.read = self.read.saturating_add(wide(span.len()));
        }
        Ok(self.list.within(self.loan.as_ref(), &span).unwrap_or_default().as_chunks::<2>().0)
    }
}

struct Ranking<'a> {
    seeking: &'a Seeking<'a>,
    barred: &'a RowSet,
    bar: &'a Bar,
    bounds: Vec<f64>,
    leaders: Leaders<Entrant>,
    fresh: Vec<u64>,
}

pub fn best_read(
    seeking: &Seeking<'_>,
    wanted: &[Wanted],
    barred: &RowSet,
    most: usize,
) -> Result<Vec<Found>, Failure> {
    best_above(seeking, wanted, barred, &Bar::of(most))
}

pub fn best_above(seeking: &Seeking<'_>, wanted: &[Wanted], barred: &RowSet, bar: &Bar) -> Result<Vec<Found>, Failure> {
    let rarest_first = rarest_first(wanted);
    let bounds = bounds_of(&rarest_first, barred);
    seeking.survey.add_ranges(wide(bounds.iter().filter(|bound| bound.is_sign_positive()).count()));
    if bar.most() == 0 {
        return Ok(Vec::new());
    }
    let mut window: Vec<RangeSums> = std::iter::repeat_with(RangeSums::closed).take(WINDOW_RANGES).collect();
    let mut ranking = Ranking { seeking, barred, bar, bounds, leaders: Leaders::of(bar.most()), fresh: Vec::new() };
    let mut followed: Vec<Followed<'_>> = rarest_first.iter().map(|term| Followed::of(term)).collect();
    ranking.seed(&mut followed, &mut window)?;
    ranking.sweep(&mut followed, &mut window)?;
    seeking.survey.note_score(window.iter().map(RangeSums::added).sum());
    let read = followed.iter().map(|term| term.read).sum();
    seeking.survey.add_bytes(read);
    seeking.survey.add_postings(read / 2);
    let ranked = ranking.leaders.in_order().into_iter();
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

impl Ranking<'_> {
    fn open(&self, range: u32) -> Option<f64> {
        self.bounds.get(at(range)).copied().filter(|bound| *bound > 0.0 && *bound >= self.bar.height())
    }

    fn seeded(&self) -> Vec<Reach> {
        let reach = |range: u32| Some(Reach { bound: self.open(range)?, range });
        let mut order: Vec<Reach> = (0..thin(self.bounds.len())).filter_map(reach).collect();
        let first = order.len().min(SEEDED);
        if first < order.len() {
            order.select_nth_unstable_by(first, falling);
        }
        order.truncate(first);
        order.sort_unstable_by(falling);
        order
    }

    fn seed(&mut self, followed: &mut [Followed<'_>], window: &mut [RangeSums]) -> Result<(), Failure> {
        let Some(alone) = window.get_mut(..1) else { return Ok(()) };
        for Reach { range, .. } in self.seeded() {
            self.rank(followed, alone, range)?;
            for term in followed.iter_mut() {
                term.next = 0;
            }
            let Some(bound) = self.bounds.get_mut(at(range)) else { continue };
            *bound = SHUT;
        }
        Ok(())
    }

    fn sweep(&mut self, followed: &mut [Followed<'_>], window: &mut [RangeSums]) -> Result<(), Failure> {
        for first in (0..thin(self.bounds.len())).step_by(WINDOW_RANGES) {
            self.rank(followed, window, first)?;
        }
        Ok(())
    }

    fn rank(&mut self, followed: &mut [Followed<'_>], window: &mut [RangeSums], first: u32) -> Result<(), Failure> {
        for (range, sums) in (first..).zip(&mut *window) {
            if let Some(bound) = self.open(range) {
                sums.begin(bound);
            }
        }
        if !window.iter().any(RangeSums::is_open) {
            return Ok(());
        }
        for term in followed {
            self.add(term, window, first)?;
        }
        for (range, sums) in (first..).zip(window).filter(|(_, sums)| sums.is_open()) {
            self.settle(range, sums);
        }
        Ok(())
    }

    fn add(&self, term: &mut Followed<'_>, window: &mut [RangeSums], first: u32) -> Result<(), Failure> {
        let (list, rarity) = (term.list, term.rarity);
        term.enter(first);
        while let Some(head) = list.heads.get(term.next) {
            let Some(sums) = window.get_mut(at(head.range.saturating_sub(first))) else { break };
            if sums.is_open() && sums.reaches(self.bar.height(), head.entries()) {
                let hits = term.read(head, self.seeking)?;
                list.rising(hits)?;
                let shown = sums.add(hits, TermWeight { rarity, most: head.most }, self.bar.height());
                list.sound(head, shown)?;
            }
            term.next = term.next.saturating_add(1);
        }
        Ok(())
    }

    fn settle(&mut self, range: u32, sums: &mut RangeSums) {
        let first = range.saturating_mul(RANGE);
        for found in sums.settled(self.bar.height()) {
            let (row, score) = (first.saturating_add(u32::from(found.offset)), found.sum.to_bits());
            if !self.barred.contains(row) && self.leaders.offer(Entrant { score: Reverse(score), row }) {
                self.fresh.push(score);
            }
        }
        sums.close();
        if !self.fresh.is_empty() {
            self.bar.raise(&mut self.fresh);
        }
    }
}
