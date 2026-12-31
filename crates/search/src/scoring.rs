use std::sync::Arc;

use sift_core::query::Query;
use sift_core::rows::{RowSet, absent, complement};
use sift_index::bar::Bar;
use sift_index::best::{Found, Seeking, Wanted, best_above, best_read};
use sift_index::collection::Collection;
use sift_index::snapshot::Part;
use sift_index::words::Survey;
use sift_sched::pool::{Job, Lost, Pool};
use sift_store::failure::Failure;

use crate::gleaning::{FIRST_LOOK, GleanedSoFar, standing};
use crate::phrases::Quotes;
use crate::side_by_side::QuotedWords;

const LOT_ROWS: usize = 1 << 10;

pub(crate) struct Scorable {
    pub(crate) phrasing: usize,
    pub(crate) collection: Arc<Collection>,
    pub(crate) part: Part,
    pub(crate) query: Arc<Query>,
    pub(crate) wanted: Vec<Wanted>,
    pub(crate) words: QuotedWords,
    pub(crate) barred: Arc<RowSet>,
    pub(crate) survey: Arc<Survey>,
}

#[derive(Clone, Copy)]
pub(crate) struct Depth {
    pub(crate) first: usize,
    pub(crate) most: usize,
}

#[derive(Clone)]
pub(crate) enum Unscored {
    Unread(Failure),
    Broke,
}

impl From<Failure> for Unscored {
    fn from(failure: Failure) -> Self {
        Self::Unread(failure)
    }
}

pub(crate) type ScoreJob<T> = Job<Result<T, Unscored>>;

pub(crate) fn done<T: Send + 'static>(pool: &Pool, tasks: Vec<ScoreJob<T>>) -> Vec<Result<T, Unscored>> {
    let settled = |answer| match answer {
        Ok(made) => made,
        Err(Lost::Broke(_)) => Err(Unscored::Broke),
    };
    pool.urgent(tasks).into_iter().map(settled).collect()
}

impl Scorable {
    fn seeking(&self) -> Seeking<'_> {
        Seeking { io: self.collection.working(), survey: self.survey.as_ref() }
    }

    fn best(&self, barred: &RowSet, most: usize) -> Result<Vec<Found>, Failure> {
        best_read(&self.seeking(), &self.wanted, barred, most)
    }

    fn best_above(&self, bar: &Bar) -> Result<Vec<Found>, Failure> {
        best_above(&self.seeking(), &self.wanted, &self.barred, bar)
    }

    pub(crate) fn quoted(&self) -> bool {
        !self.query.required().is_empty()
    }

    pub(crate) fn quotes(&self) -> Quotes<'_> {
        let Self { collection, part, query, survey, .. } = self;
        Quotes { io: collection.working(), part, query, survey }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct RowsOwed {
    pub(crate) rows: usize,
    pub(crate) failed: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Remaining {
    Ranked,
    Unlikely,
    Nothing,
}

pub(crate) struct RowsFound {
    pub(crate) source: RowSource,
    pub(crate) rows: Vec<Found>,
    pub(crate) owed: RowsOwed,
    pub(crate) left: Remaining,
}

pub(crate) struct RowSource {
    listing: Arc<Scorable>,
    bar: Arc<Bar>,
    ranked: Option<Vec<Found>>,
    standing: Option<RowSet>,
    so_far: GleanedSoFar,
}

impl RowSource {
    pub(crate) fn of(listing: &Arc<Scorable>, bar: &Arc<Bar>) -> Self {
        let (listing, bar) = (Arc::clone(listing), Arc::clone(bar));
        Self { listing, bar, ranked: None, standing: None, so_far: GleanedSoFar::default() }
    }

    pub(crate) const fn listing(&self) -> &Arc<Scorable> {
        &self.listing
    }

    pub(crate) fn looked(mut self, first: usize, owed: RowsOwed) -> Result<RowsFound, Failure> {
        let listing = Arc::clone(&self.listing);
        if !listing.quoted() {
            let rows = listing.best_above(&self.bar)?;
            return Ok(RowsFound { source: self, rows, owed, left: Remaining::Nothing });
        }
        if let Some(standing) = self.standing.take() {
            return self.next_standing(standing, owed);
        }
        let ranked = match self.ranked.take() {
            Some(ranked) => ranked,
            None => listing.best(&listing.barred, first)?,
        };
        let rows = self.gleaned(&ranked, owed)?;
        let left = match self.so_far.passed() >= ranked.len() && ranked.len() < first {
            true => Remaining::Nothing,
            false if rows.len() < owed.rows => Remaining::Unlikely,
            false => Remaining::Ranked,
        };
        self.ranked = Some(ranked);
        let owed = RowsOwed { rows: owed.rows.saturating_sub(rows.len()), ..owed };
        Ok(RowsFound { source: self, rows, owed, left })
    }

    fn next_standing(mut self, mut standing: RowSet, owed: RowsOwed) -> Result<RowsFound, Failure> {
        let rows = self.listing.best(&complement(&standing), owed.rows)?;
        for one in &rows {
            standing.remove(one.row);
        }
        self.standing = Some(standing);
        let left = if rows.len() < owed.rows { Remaining::Nothing } else { Remaining::Ranked };
        Ok(RowsFound { source: self, rows, owed, left })
    }

    fn gleaned(&mut self, ranked: &[Found], owed: RowsOwed) -> Result<Vec<Found>, Failure> {
        let Scorable { query, words, .. } = self.listing.as_ref();
        let single = query.required().into_iter().flatten().all(|side| side.len() < 2);
        let most_ahead = if single { owed.rows.max(FIRST_LOOK) } else { usize::MAX };
        let mut rows = Vec::new();
        while rows.len() < owed.rows {
            let rest = ranked.get(self.so_far.passed()..).unwrap_or_default();
            let ahead = self.so_far.ahead(owed.rows.saturating_sub(rows.len()), owed.failed);
            if rest.is_empty() || (self.so_far.passed() > 0 && ahead > most_ahead.min(rest.len())) {
                break;
            }
            let near = rest.get(..ahead).unwrap_or(rest);
            let held = standing(&self.listing.quotes(), words, near)?;
            self.so_far.note(near.len(), held.len());
            rows.extend(held);
        }
        Ok(rows)
    }

    pub(crate) fn settle(&mut self, mut standing: RowSet) -> Arc<RowSet> {
        let barred = complement(&standing);
        for one in self.ranked.take().iter().flatten().take(self.so_far.passed()) {
            standing.remove(one.row);
        }
        self.standing = Some(standing);
        Arc::new(barred)
    }
}

pub(crate) fn standing_in(pool: &Pool, listings: &[&Arc<Scorable>]) -> Vec<Result<RowSet, Unscored>> {
    let (mut places, mut tasks) = (Vec::new(), Vec::<ScoreJob<Vec<u32>>>::new());
    for (place, listing) in listings.iter().enumerate() {
        for rows in absent(&listing.barred).collect::<Vec<u32>>().chunks(LOT_ROWS) {
            let (listing, rows) = (Arc::clone(listing), rows.to_vec());
            tasks.push(Box::new(move || Ok(listing.words.standing(&listing.quotes(), rows)?)));
            places.push(place);
        }
    }
    let mut standing: Vec<Result<RowSet, Unscored>> =
        listings.iter().map(|listing| Ok(RowSet::empty(listing.barred.rows()))).collect();
    for (place, lot) in places.into_iter().zip(done(pool, tasks)) {
        let Some(whole) = standing.get_mut(place) else { continue };
        match lot {
            Ok(rows) => whole.iter_mut().for_each(|whole| rows.iter().for_each(|row| whole.insert(*row))),
            Err(fault) => *whole = Err(fault),
        }
    }
    standing
}
