use std::sync::Arc;

use sift_core::num::{at, thin, wide};
use sift_core::query::Query;
use sift_core::rows::RowSet;
use sift_core::score::rarity;
use sift_core::time::{Clock, Deadline};
use sift_index::best::{Best, Wanted, best};
use sift_index::collection::Collection;
use sift_index::lexicon::List;
use sift_index::snapshot::{Part, Snapshot};
use sift_sched::pool::{Job, Pool};
use sift_store::failure::Failure;

use crate::answer::Scope;

pub(crate) const GATHER: usize = 200;

#[derive(Clone, Copy)]
pub(crate) struct Candidate {
    pub(crate) score: f64,
    pub(crate) scope: u32,
    pub(crate) part: u32,
    pub(crate) row: u32,
}

impl Candidate {
    pub(crate) const fn place(&self) -> (u32, u32, u32) {
        (self.scope, self.part, self.row)
    }
}

pub(crate) struct Gathered {
    pub(crate) candidates: Vec<Candidate>,
    pub(crate) whole: bool,
}

impl Gathered {
    pub(crate) const EMPTY: Self = Self { candidates: Vec::new(), whole: true };
}

pub(crate) struct Held {
    pub(crate) name: String,
    pub(crate) collection: Arc<Collection>,
    pub(crate) snapshot: Arc<Snapshot>,
}

pub(crate) struct Asked<'a> {
    pub(crate) pool: &'a Pool,
    pub(crate) held: Vec<Held>,
    pub(crate) clock: &'a dyn Clock,
    pub(crate) deadline: Deadline,
}

impl<'a> Asked<'a> {
    pub(crate) fn new(pool: &'a Pool, scopes: &'a [Scope], clock: &'a dyn Clock, deadline: Deadline) -> Self {
        let held = scopes.iter().map(|scope| Held {
            name: scope.name.clone(),
            collection: Arc::clone(&scope.collection),
            snapshot: scope.collection.snapshot(),
        });
        Self { pool, held: held.collect(), clock, deadline }
    }

    pub(crate) fn late(&self) -> bool {
        self.deadline.passed(self.clock)
    }

    pub(crate) fn part(&self, scope: u32, part: u32) -> Option<&Part> {
        self.held.get(at(scope))?.snapshot.parts().get(at(part))
    }
}

pub(crate) struct Words {
    pub(crate) found: Vec<Gathered>,
    pub(crate) faults: Vec<String>,
}

struct Lists {
    wanted: Vec<Option<List>>,
    held: Vec<u64>,
    barred: RowSet,
    live: u64,
}

struct Place {
    phrasing: usize,
    scope: u32,
    part: u32,
    collection: Arc<Collection>,
}

pub(crate) fn gathered(asked: &Asked<'_>, queries: &[Arc<Query>]) -> Words {
    let deadline = asked.deadline;
    let mut places = Vec::new();
    let mut loading: Vec<Job<Result<Lists, Failure>>> = Vec::new();
    for (phrasing, query) in queries.iter().enumerate() {
        for (scope, held) in asked.held.iter().enumerate() {
            for (number, part) in held.snapshot.parts().iter().enumerate() {
                let (collection, query, part) = (Arc::clone(&held.collection), Arc::clone(query), part.clone());
                places.push(Place {
                    phrasing,
                    scope: thin(scope),
                    part: thin(number),
                    collection: Arc::clone(&collection),
                });
                loading.push(Box::new(move || lists(&collection, &part, &query, deadline)));
            }
        }
    }
    let mut words = Words { found: queries.iter().map(|_| Gathered::EMPTY).collect(), faults: Vec::new() };
    let mut loaded = Vec::new();
    for (place, lists) in places.into_iter().zip(asked.pool.urgent(deadline, loading)) {
        match lists {
            Some(Ok(lists)) => loaded.push((place, lists)),
            Some(Err(Failure::Late(_))) | None => late(&mut words, place.phrasing),
            Some(Err(failure)) => faulted(asked, &mut words, place.scope, &failure),
        }
    }
    let rarities = rarities(queries, &loaded);
    scored(asked, loaded, &rarities, &mut words);
    for found in &mut words.found {
        found.candidates.sort_by(|one, other| other.score.total_cmp(&one.score).then(one.place().cmp(&other.place())));
        found.candidates.truncate(GATHER);
    }
    words
}

fn late(words: &mut Words, phrasing: usize) {
    if let Some(found) = words.found.get_mut(phrasing) {
        found.whole = false;
    }
}

fn faulted(asked: &Asked<'_>, words: &mut Words, scope: u32, failure: &Failure) {
    let name = asked.held.get(at(scope)).map_or("a collection", |held| held.name.as_str());
    let note = format!("{name} was left out: {failure}");
    if !words.faults.contains(&note) {
        words.faults.push(note);
    }
}

fn rarities(queries: &[Arc<Query>], loaded: &[(Place, Lists)]) -> Vec<Arc<Vec<f64>>> {
    let mut rarities = Vec::new();
    for (phrasing, query) in queries.iter().enumerate() {
        let own = || loaded.iter().filter(move |(place, _)| place.phrasing == phrasing);
        let live: u64 = own().map(|(_, lists)| lists.live).sum();
        let holding = |term: usize| own().filter_map(|(_, lists)| lists.held.get(term)).sum::<u64>();
        rarities.push(Arc::new((0..query.wanted.len()).map(|term| rarity(live, holding(term))).collect()));
    }
    rarities
}

fn scored(asked: &Asked<'_>, loaded: Vec<(Place, Lists)>, rarities: &[Arc<Vec<f64>>], words: &mut Words) {
    let deadline = asked.deadline;
    let mut places = Vec::new();
    let mut scoring: Vec<Job<Best>> = Vec::new();
    for (place, lists) in loaded {
        let rarities = rarities.get(place.phrasing).cloned().unwrap_or_default();
        let collection = Arc::clone(&place.collection);
        scoring.push(Box::new(move || {
            let weighed = lists.wanted.into_iter().zip(rarities.iter());
            let wanted: Vec<Wanted> =
                weighed.filter_map(|(list, rarity)| Some(Wanted { list: list?, rarity: *rarity })).collect();
            best(&wanted, &lists.barred, GATHER, &mut || deadline.passed(collection.clock()))
        }));
        places.push(place);
    }
    for (place, scored) in places.into_iter().zip(asked.pool.urgent(deadline, scoring)) {
        let Some(found) = words.found.get_mut(place.phrasing) else { continue };
        found.whole &= scored.as_ref().is_some_and(|best| best.whole);
        let rows = scored.into_iter().flat_map(|best| best.found);
        let (scope, part) = (place.scope, place.part);
        found.candidates.extend(rows.map(|row| Candidate { score: row.score, scope, part, row: row.row }));
    }
}

fn lists(collection: &Collection, part: &Part, query: &Query, deadline: Deadline) -> Result<Lists, Failure> {
    let io = collection.io(deadline);
    let lexicon = &part.opened.lexicon;
    let clean = part.dead.count() == 0;
    let mut barred = part.dead.as_ref().clone();
    for term in &query.unwanted {
        let list = lexicon.list(io, term)?;
        list.iter().flat_map(List::rows).for_each(|row| barred.insert(row));
    }
    let mut wanted = Vec::new();
    let mut held = Vec::new();
    for term in &query.wanted {
        let list = lexicon.list(io, term)?;
        let live = list.iter().flat_map(List::rows).filter(|row| !clean && !part.dead.contains(*row)).count();
        held.push(if clean { u64::from(lexicon.held(term)) } else { wide(live) });
        wanted.push(list);
    }
    Ok(Lists { wanted, held, barred, live: u64::from(lexicon.rows() - part.dead.count()) })
}
