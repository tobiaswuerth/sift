use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use sift_core::num::at;
use sift_core::query::Query;
use sift_core::rows::{Ranks, RowSet};
use sift_index::best::{Found, Seeking, Wanted, best_read};
use sift_index::collection::Collection;
use sift_index::rows::RANGE;
use sift_index::snapshot::Part;
use sift_index::words::Survey;
use sift_sched::pool::{Job, Lost, Pool};
use sift_store::failure::Failure;

use crate::phrases::{Quotes, checked, complement, holding};

const LOT_ROWS: u32 = 4 << 10;

pub(crate) struct Scorable {
    pub(crate) collection: Arc<Collection>,
    pub(crate) part: Part,
    pub(crate) query: Arc<Query>,
    pub(crate) wanted: Vec<Wanted>,
    pub(crate) barred: Arc<RowSet>,
    pub(crate) survey: Arc<Survey>,
}

#[derive(Clone, Copy)]
pub(crate) struct Depth {
    pub(crate) first: usize,
    pub(crate) most: usize,
}

pub(crate) enum Unscored {
    Unread(Failure),
    Broke,
}

impl From<Failure> for Unscored {
    fn from(failure: Failure) -> Self {
        Self::Unread(failure)
    }
}

pub(crate) type Scored = Result<Vec<Found>, Unscored>;

type ScoreJob<T> = Job<Result<T, Unscored>>;

enum FirstLook {
    Ended(Vec<Found>),
    Open,
}

impl Scorable {
    fn best(&self, barred: &RowSet, most: usize) -> Result<Vec<Found>, Failure> {
        let seeking = Seeking { io: self.collection.working(), survey: self.survey.as_ref() };
        best_read(&seeking, &self.wanted, barred, most)
    }

    fn quotes(&self) -> Quotes<'_> {
        Quotes { io: self.collection.working(), part: &self.part, query: &self.query }
    }

    fn begun(&self, depth: Depth) -> Result<FirstLook, Failure> {
        if self.query.required().is_empty() {
            return self.best(&self.barred, depth.most).map(FirstLook::Ended);
        }
        let found = self.best(&self.barred, depth.first)?;
        let kept = checked(&self.quotes(), &found, depth.most)?;
        let ended = found.len() < depth.first || kept.len() >= depth.most;
        Ok(if ended { FirstLook::Ended(kept) } else { FirstLook::Open })
    }

    fn holding(&self, rows: Range<u32>) -> Result<Vec<u32>, Failure> {
        let mut held = Vec::new();
        for first in rows.clone().step_by(at(RANGE)) {
            let end = first.saturating_add(RANGE).min(rows.end);
            let open: Vec<u32> = (first..end).filter(|row| !self.barred.contains(*row)).collect();
            held.extend(holding(&self.quotes(), &open)?);
        }
        Ok(held)
    }
}

pub(crate) fn scored(pool: &Pool, listings: &[Arc<Scorable>], depth: Depth) -> Vec<Scored> {
    let first = listings.iter().map(|listing| -> ScoreJob<FirstLook> {
        let listing = Arc::clone(listing);
        Box::new(move || Ok(listing.begun(depth)?))
    });
    let (mut scored, mut open, mut places) = (Vec::new(), Vec::new(), Vec::new());
    for (listing, begun) in listings.iter().zip(done(pool, first.collect())) {
        scored.push(match begun {
            Ok(FirstLook::Ended(found)) => Ok(found),
            Ok(FirstLook::Open) => {
                places.push(scored.len());
                open.push(Arc::clone(listing));
                Ok(Vec::new())
            }
            Err(fault) => Err(fault),
        });
    }
    let mut whole: BTreeMap<usize, Scored> = places.into_iter().zip(scored_whole(pool, &open, depth.most)).collect();
    scored.into_iter().enumerate().map(|(place, at_first)| whole.remove(&place).unwrap_or(at_first)).collect()
}

fn done<T: Send + 'static>(pool: &Pool, tasks: Vec<ScoreJob<T>>) -> Vec<Result<T, Unscored>> {
    let settled = |answer| match answer {
        Ok(made) => made,
        Err(Lost::Broke(_)) => Err(Unscored::Broke),
    };
    pool.urgent(tasks).into_iter().map(settled).collect()
}

fn scored_whole(pool: &Pool, open: &[Arc<Scorable>], most: usize) -> Vec<Scored> {
    let ranking = open.iter().zip(held_by(pool, open)).map(|(listing, held)| -> ScoreJob<Vec<Found>> {
        let listing = Arc::clone(listing);
        Box::new(move || {
            let held = held?;
            if held.count() == 0 {
                return Ok(Vec::new());
            }
            Ok(listing.best(&complement(&held), most)?)
        })
    });
    done(pool, ranking.collect())
}

fn held_by(pool: &Pool, open: &[Arc<Scorable>]) -> Vec<Result<RowSet, Unscored>> {
    let (mut places, mut tasks) = (Vec::new(), Vec::<ScoreJob<Vec<u32>>>::new());
    for (place, listing) in open.iter().enumerate() {
        for rows in lots(&listing.barred) {
            let listing = Arc::clone(listing);
            tasks.push(Box::new(move || Ok(listing.holding(rows)?)));
            places.push(place);
        }
    }
    let mut held: Vec<Result<RowSet, Unscored>> =
        open.iter().map(|listing| Ok(RowSet::empty(listing.barred.rows()))).collect();
    for (place, lot) in places.into_iter().zip(done(pool, tasks)) {
        let Some(whole) = held.get_mut(place) else { continue };
        match lot {
            Ok(rows) => whole.iter_mut().for_each(|whole| rows.iter().for_each(|row| whole.insert(*row))),
            Err(fault) => *whole = Err(fault),
        }
    }
    held
}

fn lots(barred: &RowSet) -> Vec<Range<u32>> {
    let ranks = Ranks::of(barred);
    let mut lots = Vec::new();
    for first in (0..barred.rows()).step_by(at(LOT_ROWS)) {
        let end = first.saturating_add(LOT_ROWS).min(barred.rows());
        let shut = ranks.before(barred, end).saturating_sub(ranks.before(barred, first));
        if shut < end.saturating_sub(first) {
            lots.push(first..end);
        }
    }
    lots
}
