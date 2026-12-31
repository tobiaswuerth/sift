use std::cmp::Ordering;
use std::collections::VecDeque;
use std::sync::Arc;

use sift_core::rows::RowSet;
use sift_index::bar::Bar;
use sift_index::best::Found;
use sift_sched::pool::Pool;

use crate::phrases::checked;
use crate::scoring::{
    Depth, Remaining, RowSource, RowsFound, RowsOwed, Scorable, ScoreJob, Unscored, done, standing_in,
};

const TEXTS_TOGETHER: usize = 4;

pub(crate) struct Decided {
    pub(crate) found: Vec<Found>,
    pub(crate) barred: Option<Arc<RowSet>>,
}

pub(crate) type Scored = Result<Decided, Unscored>;

struct Precedence {
    score: f64,
    place: usize,
}

impl Precedence {
    fn order(&self, other: &Self) -> Ordering {
        other.score.total_cmp(&self.score).then(self.place.cmp(&other.place))
    }
}

struct Contender {
    place: usize,
    listing: Arc<Scorable>,
    source: Option<RowSource>,
    waiting: VecDeque<Found>,
    last: f64,
    proven: Vec<Found>,
    failed: usize,
    barred: Option<Arc<RowSet>>,
    fault: Option<Unscored>,
    withdrawn: bool,
}

impl Contender {
    fn of(place: usize, listing: &Arc<Scorable>, bar: &Arc<Bar>) -> Self {
        Self {
            place,
            listing: Arc::clone(listing),
            source: Some(RowSource::of(listing, bar)),
            waiting: VecDeque::new(),
            last: f64::INFINITY,
            proven: Vec::new(),
            failed: 0,
            barred: None,
            fault: None,
            withdrawn: false,
        }
    }

    fn front(&self) -> Option<Precedence> {
        self.waiting.front().map(|one| Precedence { score: one.score, place: self.place })
    }

    fn may_precede(&self, front: Option<&Precedence>) -> bool {
        let next = Precedence { score: self.last, place: self.place };
        let dry = self.source.is_some() && self.waiting.is_empty();
        dry && front.is_none_or(|front| next.order(front).is_lt())
    }

    fn take(&mut self, rows: Vec<Found>) {
        self.last = rows.last().map_or(self.last, |one| one.score);
        if self.listing.quoted() {
            self.waiting.extend(rows);
        } else {
            self.proven = rows;
        }
    }

    fn prove(&mut self, read: usize, held: Vec<Found>) {
        if self.fault.is_none() {
            self.failed = self.failed.saturating_add(read.saturating_sub(held.len()));
            self.proven.extend(held);
        }
    }

    fn fail(&mut self, fault: Unscored) {
        self.source = None;
        self.waiting.clear();
        self.proven.clear();
        self.fault = Some(fault);
        self.withdrawn = !self.listing.quoted();
    }

    fn decided(self) -> Scored {
        self.fault.map_or(Ok(Decided { found: self.proven, barred: self.barred }), Err)
    }
}

struct TextLot {
    place: usize,
    rows: Vec<Found>,
}

struct SourceAsked {
    place: usize,
    source: RowSource,
    owed: RowsOwed,
}

fn owed(contest: &[Contender], most: usize) -> usize {
    most.saturating_sub(contest.iter().map(|contender| contender.proven.len()).fold(0, usize::saturating_add))
}

fn first(contest: &[Contender]) -> Option<Precedence> {
    contest.iter().filter_map(Contender::front).min_by(Precedence::order)
}

fn picked(contest: &mut [Contender], most: usize) -> Vec<TextLot> {
    let mut lots: Vec<TextLot> = contest.iter().map(|one| TextLot { place: one.place, rows: Vec::new() }).collect();
    for _ in 0..owed(contest, most) {
        let Some(front) = first(contest).filter(|front| !contest.iter().any(|one| one.may_precede(Some(front)))) else {
            break;
        };
        let leading = contest.iter_mut().zip(&mut lots).filter(|(one, _)| one.place == front.place);
        leading.for_each(|(one, lot)| lot.rows.extend(one.waiting.pop_front()));
    }
    lots.retain(|lot| !lot.rows.is_empty());
    lots
}

fn begin_anew(contest: &mut [Contender], most: usize) {
    if !contest.iter().any(|one| one.withdrawn) {
        return;
    }
    let bar = Arc::new(Bar::of(most));
    for one in contest {
        one.withdrawn = false;
        if one.fault.is_none() {
            *one = Contender::of(one.place, &one.listing, &bar);
        }
    }
}

fn asked(contest: &mut [Contender], most: usize) -> Vec<SourceAsked> {
    begin_anew(contest, most);
    let (rows, first) = (owed(contest, most), first(contest));
    let dry = contest.iter_mut().filter(|contender| rows > 0 && contender.may_precede(first.as_ref()));
    let asked = dry.filter_map(|contender| {
        let owed = RowsOwed { rows, failed: contender.failed };
        contender.source.take().map(|source| SourceAsked { place: contender.place, source, owed })
    });
    asked.collect()
}

struct Proving<'a> {
    pool: &'a Pool,
    contenders: Vec<Contender>,
    depth: Depth,
}

impl Proving<'_> {
    fn of_each<T>(&mut self, part: fn(&mut [Contender], usize) -> Vec<T>) -> Vec<T> {
        let contests = self.contenders.chunk_by_mut(|one, next| one.listing.phrasing == next.listing.phrasing);
        contests.flat_map(|contest| part(contest, self.depth.most)).collect()
    }

    fn read(&mut self, picked: Vec<TextLot>) {
        let (mut read, mut tasks) = (Vec::new(), Vec::<ScoreJob<Vec<Found>>>::new());
        for TextLot { place, mut rows } in picked {
            let Some(contender) = self.contenders.get(place) else { continue };
            rows.sort_unstable_by_key(|one| one.row);
            for near in rows.chunks(TEXTS_TOGETHER) {
                let (listing, near) = (Arc::clone(&contender.listing), near.to_vec());
                read.push(TextLot { place, rows: near.clone() });
                tasks.push(Box::new(move || Ok(checked(&listing.quotes(), &near, near.len())?)));
            }
        }
        for (TextLot { place, rows }, held) in read.into_iter().zip(done(self.pool, tasks)) {
            let Some(contender) = self.contenders.get_mut(place) else { continue };
            match held {
                Ok(held) => contender.prove(rows.len(), held),
                Err(fault) => contender.fail(fault),
            }
        }
    }

    fn refill(&mut self, mut asked: Vec<SourceAsked>) {
        while !asked.is_empty() {
            let first = self.depth.first;
            let (mut places, mut looks) = (Vec::new(), Vec::<ScoreJob<RowsFound>>::new());
            for SourceAsked { place, source, owed } in asked {
                places.push(place);
                looks.push(Box::new(move || Ok(source.looked(first, owed)?)));
            }
            let found = places.into_iter().zip(done(self.pool, looks));
            let unlikely = found.filter_map(|(place, found)| self.taken(place, found)).collect();
            asked = self.passed_over(unlikely);
        }
    }

    fn taken(&mut self, place: usize, found: Result<RowsFound, Unscored>) -> Option<SourceAsked> {
        let contender = self.contenders.get_mut(place)?;
        let RowsFound { source, rows, owed, left } = match found {
            Ok(found) => found,
            Err(fault) => {
                contender.fail(fault);
                return None;
            }
        };
        contender.take(rows);
        match left {
            Remaining::Unlikely => return Some(SourceAsked { place, source, owed }),
            Remaining::Ranked => contender.source = Some(source),
            Remaining::Nothing => {}
        }
        None
    }

    fn passed_over(&mut self, unlikely: Vec<SourceAsked>) -> Vec<SourceAsked> {
        let listings: Vec<&Arc<Scorable>> = unlikely.iter().map(|one| one.source.listing()).collect();
        let passes = standing_in(self.pool, &listings);
        let mut again = Vec::new();
        for (mut one, standing) in unlikely.into_iter().zip(passes) {
            let Some(contender) = self.contenders.get_mut(one.place) else { continue };
            match standing {
                Ok(rows) => {
                    contender.barred = Some(one.source.settle(rows));
                    again.push(one);
                }
                Err(fault) => contender.fail(fault),
            }
        }
        again
    }
}

fn entered(listings: &[Arc<Scorable>], most: usize) -> Vec<Contender> {
    let mut contenders = Vec::new();
    for contest in listings.chunk_by(|one, next| one.phrasing == next.phrasing) {
        let bar = Arc::new(Bar::of(most));
        for listing in contest {
            contenders.push(Contender::of(contenders.len(), listing, &bar));
        }
    }
    contenders
}

pub(crate) fn scored(pool: &Pool, listings: &[Arc<Scorable>], depth: Depth) -> Vec<Scored> {
    let mut proving = Proving { pool, contenders: entered(listings, depth.most), depth };
    loop {
        let picked = proving.of_each(picked);
        if !picked.is_empty() {
            proving.read(picked);
            continue;
        }
        let asked = proving.of_each(asked);
        if asked.is_empty() {
            return proving.contenders.into_iter().map(Contender::decided).collect();
        }
        proving.refill(asked);
    }
}
