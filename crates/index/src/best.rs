use std::borrow::Cow;
use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;
use std::ops::Range;

use sift_core::num::{at, thin};
use sift_core::rows::{RowSet, complement, occupied};
use sift_core::score::weighed;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::rows::RANGE;
use crate::words::{List, RangeHead, Survey};

const SEEDED: usize = 64;
const STRETCH: usize = 64 << 10;
const GAP: usize = 4 << 10;
const SLOTS: usize = 128;
const UNREACHED: f64 = -1.0;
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
}

impl Top {
    fn worst(&self) -> Option<&Entrant> {
        self.held.peek().filter(|_| self.held.len() >= self.most)
    }

    fn beats(&self, bound: f64) -> bool {
        self.worst().is_some_and(|worst| bound.to_bits() < worst.score.0)
    }

    fn offer(&mut self, row: u32, score: f64) {
        let kept = Entrant { score: Reverse(score.to_bits()), row };
        if self.worst().is_some_and(|worst| kept >= *worst) {
            return;
        }
        self.held.push(kept);
        if self.held.len() > self.most {
            self.held.pop();
        }
    }
}

struct Ceilings {
    held: Vec<f64>,
    reached: u64,
    scored: RowSet,
}

impl Ceilings {
    fn wanted(&self, range: u32, top: &Top) -> bool {
        let open = |bound: &f64| *bound > 0.0 && !top.beats(*bound);
        !self.scored.contains(range) && self.held.get(at(range)).is_some_and(open)
    }
}

fn rarest_first(wanted: &[Wanted]) -> Vec<&Wanted> {
    let mut ordered: Vec<&Wanted> = wanted.iter().collect();
    ordered.sort_by(|left, right| right.rarity.total_cmp(&left.rarity));
    ordered
}

struct Picking<'a> {
    rarest_first: &'a [&'a Wanted],
    barred: &'a RowSet,
    seeking: &'a Seeking<'a>,
}

impl Picking<'_> {
    fn hits<'l>(&self, list: &'l List, head: &RangeHead) -> Result<Cow<'l, [u8]>, Failure> {
        let kept = || Cow::Borrowed(list.bytes.get(head.span.clone()).unwrap_or_default());
        let read = list.stretch(self.seeking.io, &head.span, self.seeking.survey)?;
        Ok(read.map_or_else(kept, Cow::Owned))
    }
}

struct Scoring {
    sums: [f64; SLOTS],
    seen: [bool; SLOTS],
    touched: Vec<u8>,
    peak: f64,
    counted: u64,
}

impl Scoring {
    fn add(&mut self, hits: &[u8], rarity: f64) -> Option<u8> {
        let mut most = None;
        for &[offset, impact] in hits.as_chunks::<2>().0 {
            most = most.max(Some(impact));
            let slot = usize::from(offset);
            let Some((sum, seen)) = self.sums.get_mut(slot).zip(self.seen.get_mut(slot)) else { continue };
            if !*seen {
                *seen = true;
                self.touched.push(offset);
            }
            *sum += weighed(rarity, impact);
            self.peak = self.peak.max(*sum);
            self.counted = self.counted.saturating_add(1);
        }
        most
    }

    fn settle(&mut self, range: u32, picking: &Picking<'_>, top: &mut Top) {
        let first = range.saturating_mul(RANGE);
        for offset in self.touched.drain(..) {
            let slot = usize::from(offset);
            let Some((sum, seen)) = self.sums.get_mut(slot).zip(self.seen.get_mut(slot)) else { continue };
            let row = first.saturating_add(u32::from(offset));
            if !picking.barred.contains(row) {
                top.offer(row, *sum);
            }
            (*sum, *seen) = (0.0, false);
        }
        picking.seeking.survey.note_score(self.counted);
        (self.peak, self.counted) = (0.0, 0);
    }
}

struct Followed<'a> {
    list: &'a List,
    rarity: f64,
    next: usize,
    held: Cow<'a, [u8]>,
    from: usize,
    head: Option<&'a RangeHead>,
    most: f64,
}

impl<'a> Followed<'a> {
    fn of(term: &'a Wanted) -> Self {
        Followed {
            list: &term.list,
            rarity: term.rarity,
            next: 0,
            held: Cow::Borrowed(&term.list.bytes),
            from: 0,
            head: None,
            most: 0.0,
        }
    }

    fn enter(&mut self, range: u32) {
        let heads = &self.list.heads;
        while heads.get(self.next).is_some_and(|head| head.range < range) {
            self.next = self.next.saturating_add(1);
        }
        self.head = heads.get(self.next).filter(|head| head.range == range);
        self.most = self.head.map_or(0.0, |head| weighed(self.rarity, head.most));
    }

    fn within(&self, span: &Range<usize>) -> Option<&[u8]> {
        let start = span.start.checked_sub(self.from)?;
        let end = span.end.checked_sub(self.from)?;
        self.held.get(start..end)
    }

    fn stretch(&self, wanted: &dyn Fn(u32) -> bool) -> Range<usize> {
        let ahead = self.list.heads.get(self.next..).unwrap_or_default();
        let Some(first) = ahead.first() else { return 0..0 };
        let mut end = first.span.end;
        for later in ahead.iter().skip(1) {
            let far = later.span.end.saturating_sub(first.span.start) > STRETCH;
            if far || later.span.start.saturating_sub(end) > GAP {
                break;
            }
            if wanted(later.range) {
                end = later.span.end;
            }
        }
        first.span.start..end
    }
}

pub fn best_read(
    seeking: &Seeking<'_>,
    wanted: &[Wanted],
    barred: &RowSet,
    most: usize,
) -> Result<Vec<Found>, Failure> {
    let rarest_first = rarest_first(wanted);
    let picking = Picking { rarest_first: &rarest_first, barred, seeking };
    let mut bounds = bounds_of(&rarest_first, barred);
    seeking.survey.add_ranges(bounds.reached);
    let mut top = Top { held: BinaryHeap::new(), most };
    if most > 0 {
        let mut scoring =
            Scoring { sums: [0.0; SLOTS], seen: [false; SLOTS], touched: Vec::new(), peak: 0.0, counted: 0 };
        seed(&picking, &mut bounds, &mut top, &mut scoring)?;
        sweep(&picking, &bounds, &mut top, &mut scoring)?;
    }
    let ranked = top.held.into_sorted_vec().into_iter();
    Ok(ranked.map(|kept| Found { row: kept.row, score: f64::from_bits(kept.score.0) }).collect())
}

fn bounds_of(rarest_first: &[&Wanted], barred: &RowSet) -> Ceilings {
    let (open, limit) = (complement(barred), barred.rows().div_ceil(RANGE));
    let begun = (0..limit).map(|range| {
        let first = range.saturating_mul(RANGE);
        if occupied(&open, first..first.saturating_add(RANGE)) { UNREACHED } else { SHUT }
    });
    let mut bounds = Ceilings { held: begun.collect(), reached: 0, scored: RowSet::empty(limit) };
    for term in rarest_first {
        for head in &term.list.heads {
            let Some(bound) = bounds.held.get_mut(at(head.range)).filter(|bound| **bound > SHUT) else { continue };
            if *bound < 0.0 {
                *bound = 0.0;
                bounds.reached = bounds.reached.saturating_add(1);
            }
            *bound += weighed(term.rarity, head.most);
        }
    }
    bounds
}

fn seeded(bounds: &Ceilings) -> Vec<Reach> {
    let reachable = bounds.held.iter().enumerate().filter(|(_, bound)| **bound > 0.0);
    let mut order: Vec<Reach> = reachable.map(|(range, bound)| Reach { bound: *bound, range: thin(range) }).collect();
    let first = order.len().min(SEEDED);
    if first < order.len() {
        order.select_nth_unstable_by(first, falling);
    }
    order.truncate(first);
    order.sort_unstable_by(falling);
    order
}

fn seed(picking: &Picking<'_>, bounds: &mut Ceilings, top: &mut Top, scoring: &mut Scoring) -> Result<(), Failure> {
    for Reach { bound, range } in seeded(bounds) {
        if top.beats(bound) {
            break;
        }
        for term in picking.rarest_first {
            let place = term.list.heads.partition_point(|head| head.range < range);
            let Some(head) = term.list.heads.get(place).filter(|head| head.range == range) else { continue };
            let hits = picking.hits(&term.list, head)?;
            term.list.sound(head, scoring.add(&hits, term.rarity))?;
        }
        scoring.settle(range, picking, top);
        bounds.scored.insert(range);
    }
    Ok(())
}

fn sweep(picking: &Picking<'_>, bounds: &Ceilings, top: &mut Top, scoring: &mut Scoring) -> Result<(), Failure> {
    let mut followed: Vec<Followed<'_>> = picking.rarest_first.iter().map(|term| Followed::of(term)).collect();
    for range in 0..thin(bounds.held.len()) {
        if !bounds.wanted(range, top) {
            continue;
        }
        for term in &mut followed {
            term.enter(range);
        }
        add_while_reaching(&mut followed, picking, bounds, top, scoring)?;
        scoring.settle(range, picking, top);
    }
    Ok(())
}

fn add_while_reaching(
    mut coming: &mut [Followed<'_>],
    picking: &Picking<'_>,
    bounds: &Ceilings,
    top: &Top,
    scoring: &mut Scoring,
) -> Result<(), Failure> {
    while let Some((term, later)) = coming.split_first_mut() {
        if let Some(head) = term.head {
            follow(term, head, picking, &|ahead| bounds.wanted(ahead, top), scoring)?;
            if top.beats(most_reachable(scoring.peak, later)) {
                break;
            }
        }
        coming = later;
    }
    Ok(())
}

fn most_reachable(peak: f64, later: &[Followed<'_>]) -> f64 {
    later.iter().fold(peak, |reach, term| reach + term.most)
}

fn follow(
    term: &mut Followed<'_>,
    head: &RangeHead,
    picking: &Picking<'_>,
    wanted: &dyn Fn(u32) -> bool,
    scoring: &mut Scoring,
) -> Result<(), Failure> {
    if term.within(&head.span).is_none() {
        let stretch = term.stretch(wanted);
        let read = term.list.stretch(picking.seeking.io, &stretch, picking.seeking.survey)?;
        (term.held, term.from) = (Cow::Owned(read.unwrap_or_default()), stretch.start);
    }
    let shown = scoring.add(term.within(&head.span).unwrap_or_default(), term.rarity);
    term.list.sound(head, shown)
}
