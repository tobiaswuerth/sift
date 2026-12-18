use std::collections::HashMap;
use std::sync::Arc;

use sift_core::filter::Filter;
use sift_core::num::{at, thin, wide};
use sift_core::query::Query;
use sift_core::rows::RowSet;
use sift_core::score::rarity;
use sift_core::time::{Clock, Deadline};
use sift_index::best::{Wanted, best};
use sift_index::collection::Collection;
use sift_index::lexicon::List;
use sift_index::snapshot::{Part, Snapshot};
use sift_sched::pool::{Job, Pool};
use sift_store::failure::Failure;

use crate::answer::Scope;
use crate::filters::barred_unfiltered;
use crate::phrases::{Checked, MOST_CHECKED, barred_outside, checked};

pub(crate) const GATHER: usize = 200;

const CAPPED: &str = "more than 20,000 passages of a segment hold the words of a quoted phrase: only the 20,000 best by those words were checked for it";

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
    /// The passages the leg could have returned: live, and barred by nothing the request asks for.
    pub(crate) open: u64,
}

impl Gathered {
    pub(crate) const EMPTY: Self = Self { candidates: Vec::new(), whole: true, open: 0 };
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
    pub(crate) filter: Option<Arc<Filter>>,
}

impl<'a> Asked<'a> {
    pub(crate) fn new(
        pool: &'a Pool,
        scopes: &'a [Scope],
        clock: &'a dyn Clock,
        (deadline, filter): (Deadline, Option<Filter>),
    ) -> Self {
        let held = scopes.iter().map(|scope| Held {
            name: scope.name.clone(),
            collection: Arc::clone(&scope.collection),
            snapshot: scope.collection.snapshot(),
        });
        Self { pool, held: held.collect(), clock, deadline, filter: filter.map(Arc::new) }
    }

    pub(crate) fn late(&self) -> bool {
        self.deadline.passed(self.clock)
    }

    pub(crate) fn part(&self, scope: u32, part: u32) -> Option<&Part> {
        self.held.get(at(scope))?.snapshot.parts().get(at(part))
    }
}

/// The rows each phrasing may not return from each part: dead, filtered out, holding a word left out, or lacking a
/// word of a phrase; keyed by phrasing, scope and part.
pub(crate) type Barred = HashMap<(usize, u32, u32), Arc<RowSet>>;

pub(crate) struct Words {
    pub(crate) found: Vec<Gathered>,
    pub(crate) faults: Vec<String>,
    pub(crate) barred: Barred,
}

struct Lists {
    wanted: Vec<Option<List>>,
    held: Vec<u64>,
    barred: Arc<RowSet>,
    live: u64,
    open: u64,
    allowed: Option<u32>,
}

struct Place {
    phrasing: usize,
    scope: u32,
    part: u32,
    collection: Arc<Collection>,
    opened: Part,
    phrases: Arc<Vec<Vec<String>>>,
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
                    opened: part.clone(),
                    phrases: Arc::new(query.phrases.clone()),
                });
                let filter = asked.filter.clone();
                loading.push(Box::new(move || lists(&collection, &part, (&query, filter.as_deref()), deadline)));
            }
        }
    }
    let found = queries.iter().map(|_| Gathered::EMPTY).collect();
    let mut words = Words { found, faults: Vec::new(), barred: Barred::new() };
    let mut loaded = Vec::new();
    for (place, lists) in places.into_iter().zip(asked.pool.urgent(deadline, loading)) {
        match lists {
            Some(Ok(lists)) => {
                words.barred.insert((place.phrasing, place.scope, place.part), Arc::clone(&lists.barred));
                words.found.get_mut(place.phrasing).into_iter().for_each(|found| found.open += lists.open);
                loaded.push((place, lists));
            }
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
    words.found.get_mut(phrasing).into_iter().for_each(|found| found.whole = false);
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
    let mut scoring: Vec<Job<Result<Checked, Failure>>> = Vec::new();
    for (place, lists) in loaded {
        if lists.allowed.is_some_and(|allowed| allowed > MOST_CHECKED) && !words.faults.contains(&CAPPED.to_owned()) {
            words.faults.push(CAPPED.to_owned());
        }
        let rarities = rarities.get(place.phrasing).cloned().unwrap_or_default();
        let (collection, part, phrases) =
            (Arc::clone(&place.collection), place.opened.clone(), Arc::clone(&place.phrases));
        scoring.push(Box::new(move || {
            let weighed = lists.wanted.into_iter().zip(rarities.iter());
            let wanted: Vec<Wanted> =
                weighed.filter_map(|(list, rarity)| Some(Wanted { list: list?, rarity: *rarity })).collect();
            let most = lists.allowed.map_or(GATHER, |allowed| at(allowed.min(MOST_CHECKED)));
            let scored = best(&wanted, &lists.barred, most, &mut || deadline.passed(collection.clock()));
            if phrases.is_empty() {
                return Ok(Checked { found: scored.found, whole: scored.whole });
            }
            let checked = checked(&collection, &part, &phrases, scored.found, (GATHER, deadline))?;
            Ok(Checked { whole: checked.whole && scored.whole, ..checked })
        }));
        places.push(place);
    }
    for (place, scored) in places.into_iter().zip(asked.pool.urgent(deadline, scoring)) {
        let Some(found) = words.found.get_mut(place.phrasing) else { continue };
        let scored = match scored {
            Some(Ok(scored)) => scored,
            Some(Err(Failure::Late(_))) | None => {
                found.whole = false;
                continue;
            }
            Some(Err(failure)) => {
                faulted(asked, words, place.scope, &failure);
                continue;
            }
        };
        found.whole &= scored.whole;
        let (scope, part) = (place.scope, place.part);
        found.candidates.extend(scored.found.into_iter().map(|row| Candidate {
            score: row.score,
            scope,
            part,
            row: row.row,
        }));
    }
}

fn lists(
    collection: &Collection,
    part: &Part,
    (query, filter): (&Query, Option<&Filter>),
    deadline: Deadline,
) -> Result<Lists, Failure> {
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
    if let Some(filter) = filter {
        barred_unfiltered(io, lexicon, filter, &mut barred)?;
    }
    let allowed =
        if query.phrases.is_empty() { None } else { Some(barred_outside(io, part, &query.phrases, &mut barred)?) };
    let live = u64::from(lexicon.rows() - part.dead.count());
    let open = u64::from(lexicon.rows().saturating_sub(barred.count()));
    Ok(Lists { wanted, held, barred: Arc::new(barred), live, open, allowed })
}
