use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use sift_core::num::at;
use sift_core::query::Query;
use sift_core::rows::{Ranks, RowSet};
use sift_index::best::{Found, Seeking, Wanted, best_read};
use sift_index::collection::Collection;
use sift_index::snapshot::Part;
use sift_index::words::Survey;
use sift_sched::pool::{Job, Lost, Pool};
use sift_store::failure::Failure;

use crate::gleaning::{Gleaned, Persistence, gleaned};
use crate::phrases::{Quotes, checked, complement};
use crate::side_by_side::QuotedWords;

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

#[derive(Default)]
pub(crate) struct Decided {
    pub(crate) found: Vec<Found>,
    pub(crate) barred: Option<Arc<RowSet>>,
}

pub(crate) type Scored = Result<Decided, Unscored>;

type ScoreJob<T> = Job<Result<T, Unscored>>;

struct Undecided {
    listing: Arc<Scorable>,
    ranked: Vec<Found>,
    gleaned: Gleaned,
    words: QuotedWords,
}

enum FirstLook {
    Ended(Vec<Found>),
    Open(Undecided),
}

impl Scorable {
    fn best(&self, barred: &RowSet, most: usize) -> Result<Vec<Found>, Failure> {
        let seeking = Seeking { io: self.collection.working(), survey: self.survey.as_ref() };
        best_read(&seeking, &self.wanted, barred, most)
    }

    fn quotes(&self) -> Quotes<'_> {
        let Self { collection, part, query, survey, .. } = self;
        Quotes { io: collection.working(), part, query, survey }
    }
}

impl Undecided {
    fn standing(&self, rows: Range<u32>) -> Result<Vec<u32>, Failure> {
        let quotes = self.listing.quotes();
        let open = rows.filter(|row| !self.listing.barred.contains(*row)).collect();
        self.words.standing(&quotes, &quotes.query.required(), open)
    }

    fn best(&self, standing: &RowSet, most: usize) -> Result<Vec<Found>, Failure> {
        let quotes = self.listing.quotes();
        let mut kept = self.gleaned.kept.clone();
        let mut left = standing.clone();
        for one in &self.ranked {
            left.remove(one.row);
        }
        let unseen = self.ranked.iter().skip(self.gleaned.passed);
        let mut next: Vec<Found> = unseen.filter(|one| standing.contains(one.row)).copied().collect();
        let (mut depth, mut last) = (most, left.count() == 0);
        loop {
            kept.extend(checked(&quotes, &next, most.saturating_sub(kept.len()))?);
            if last || kept.len() >= most {
                return Ok(kept);
            }
            next = self.listing.best(&complement(&left), depth)?;
            last = next.len() < depth;
            for one in &next {
                left.remove(one.row);
            }
            depth = depth.saturating_mul(2);
        }
    }
}

fn begun(listing: &Arc<Scorable>, depth: Depth) -> Result<FirstLook, Failure> {
    let quotes = listing.quotes();
    let required = quotes.query.required();
    if required.is_empty() {
        return listing.best(&listing.barred, depth.most).map(FirstLook::Ended);
    }
    let ranked = listing.best(&listing.barred, depth.first)?;
    let gleaned = gleaned(&quotes, &ranked, depth.most, Persistence::WhileLikely)?;
    let exhausted = ranked.len() < depth.first && gleaned.passed >= ranked.len();
    if exhausted || gleaned.kept.len() >= depth.most {
        return Ok(FirstLook::Ended(gleaned.kept));
    }
    let words = QuotedWords::open(&quotes, &required)?;
    Ok(FirstLook::Open(Undecided { listing: Arc::clone(listing), ranked, gleaned, words }))
}

pub(crate) fn scored(pool: &Pool, listings: &[Arc<Scorable>], depth: Depth) -> Vec<Scored> {
    let first = listings.iter().map(|listing| -> ScoreJob<FirstLook> {
        let listing = Arc::clone(listing);
        Box::new(move || Ok(begun(&listing, depth)?))
    });
    let (mut scored, mut open, mut places) = (Vec::new(), Vec::new(), Vec::new());
    for begun in done(pool, first.collect()) {
        scored.push(match begun {
            Ok(FirstLook::Ended(found)) => Ok(Decided { found, barred: None }),
            Ok(FirstLook::Open(undecided)) => {
                places.push(scored.len());
                open.push(Arc::new(undecided));
                Ok(Decided::default())
            }
            Err(fault) => Err(fault),
        });
    }
    let mut whole: BTreeMap<usize, Scored> = places.into_iter().zip(decided(pool, &open, depth.most)).collect();
    scored.into_iter().enumerate().map(|(place, at_first)| whole.remove(&place).unwrap_or(at_first)).collect()
}

fn done<T: Send + 'static>(pool: &Pool, tasks: Vec<ScoreJob<T>>) -> Vec<Result<T, Unscored>> {
    let settled = |answer| match answer {
        Ok(made) => made,
        Err(Lost::Broke(_)) => Err(Unscored::Broke),
    };
    pool.urgent(tasks).into_iter().map(settled).collect()
}

fn decided(pool: &Pool, open: &[Arc<Undecided>], most: usize) -> Vec<Scored> {
    let deciding = open.iter().zip(standing_in(pool, open)).map(|(undecided, standing)| -> ScoreJob<Decided> {
        let undecided = Arc::clone(undecided);
        Box::new(move || {
            let standing = standing?;
            let found = undecided.best(&standing, most)?;
            Ok(Decided { found, barred: Some(Arc::new(complement(&standing))) })
        })
    });
    done(pool, deciding.collect())
}

fn standing_in(pool: &Pool, open: &[Arc<Undecided>]) -> Vec<Result<RowSet, Unscored>> {
    let (mut places, mut tasks) = (Vec::new(), Vec::<ScoreJob<Vec<u32>>>::new());
    for (place, undecided) in open.iter().enumerate() {
        for rows in lots(&undecided.listing.barred) {
            let undecided = Arc::clone(undecided);
            tasks.push(Box::new(move || Ok(undecided.standing(rows)?)));
            places.push(place);
        }
    }
    let mut standing: Vec<Result<RowSet, Unscored>> =
        open.iter().map(|undecided| Ok(RowSet::empty(undecided.listing.barred.rows()))).collect();
    for (place, lot) in places.into_iter().zip(done(pool, tasks)) {
        let Some(whole) = standing.get_mut(place) else { continue };
        match lot {
            Ok(rows) => whole.iter_mut().for_each(|whole| rows.iter().for_each(|row| whole.insert(*row))),
            Err(fault) => *whole = Err(fault),
        }
    }
    standing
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
