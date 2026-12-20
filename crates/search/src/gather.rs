use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use sift_core::filter::Filter;
use sift_core::held::locked;
use sift_core::num::{at, thin, wide};
use sift_core::query::Query;
use sift_core::rows::RowSet;
use sift_core::score::rarity;
use sift_core::time::{Clock, Deadline};
use sift_encode::Urgency;
use sift_index::best::{Wanted, best};
use sift_index::collection::Collection;
use sift_index::snapshot::{Part, Snapshot};
use sift_index::words::List;
use sift_sched::pool::{Job, Lost, Pool};
use sift_store::failure::Failure;

use crate::answer::Scope;
use crate::filters::bar_failing;
use crate::lack::lack;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct RowAt {
    pub(crate) scope: u32,
    pub(crate) part: u32,
    pub(crate) row: u32,
}

impl Candidate {
    pub(crate) const fn at(&self) -> RowAt {
        RowAt { scope: self.scope, part: self.part, row: self.row }
    }
}

pub(crate) fn best_first(candidates: &mut [Candidate]) {
    candidates.sort_by(|one, other| other.score.total_cmp(&one.score).then(one.at().cmp(&other.at())));
}

pub(crate) struct Gathered {
    pub(crate) candidates: Vec<Candidate>,
    pub(crate) whole: bool,
    pub(crate) open: u64,
    pub(crate) faulted: bool,
}

impl Gathered {
    pub(crate) const EMPTY: Self = Self { candidates: Vec::new(), whole: true, open: 0, faulted: false };
}

pub(crate) struct Pinned {
    pub(crate) name: String,
    pub(crate) collection: Arc<Collection>,
    pub(crate) snapshot: Arc<Snapshot>,
}

pub(crate) struct Asked<'a> {
    pub(crate) pool: &'a Pool,
    pub(crate) held: Vec<Pinned>,
    pub(crate) clock: &'a dyn Clock,
    pub(crate) deadline: Deadline,
    pub(crate) filter: Option<Arc<Filter>>,
    wounds: Mutex<Vec<Failure>>,
}

impl<'a> Asked<'a> {
    pub(crate) fn new(
        pool: &'a Pool,
        scopes: &'a [Scope],
        clock: &'a dyn Clock,
        deadline: Deadline,
        filter: Option<Filter>,
    ) -> Self {
        let held = scopes.iter().map(|scope| Pinned {
            name: scope.name.clone(),
            collection: Arc::clone(&scope.collection),
            snapshot: scope.collection.snapshot(),
        });
        Self { pool, held: held.collect(), clock, deadline, filter: filter.map(Arc::new), wounds: Mutex::default() }
    }

    pub(crate) fn wound(&self, failure: Option<&Failure>) {
        locked(&self.wounds).extend(failure.filter(|failure| failure.unusable().is_some()).cloned());
    }

    pub(crate) fn wounded(&self) -> Vec<Failure> {
        std::mem::take(&mut *locked(&self.wounds))
    }

    pub(crate) fn damage(&self) -> Vec<String> {
        let noted = |pinned: &Pinned| Some(format!("{} {}", pinned.name, lack(&pinned.snapshot)?));
        self.held.iter().filter_map(noted).collect()
    }

    pub(crate) fn late(&self) -> bool {
        self.deadline.passed(self.clock)
    }

    pub(crate) fn urgency(&self) -> Urgency {
        Urgency::Within(self.deadline.left(self.clock).div_f64(2.0))
    }

    pub(crate) fn part(&self, scope: u32, part: u32) -> Option<&Part> {
        self.held.get(at(scope))?.snapshot.parts().get(at(part))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Site {
    pub(crate) phrasing: usize,
    pub(crate) scope: u32,
    pub(crate) part: u32,
}

pub(crate) type Barred = HashMap<Site, Arc<RowSet>>;

pub(crate) struct ByWords {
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

struct Portion {
    site: Site,
    collection: Arc<Collection>,
    opened: Part,
    phrases: Arc<Vec<Vec<String>>>,
}

struct Fetched {
    portion: Portion,
    lists: Lists,
}

pub(crate) fn gathered(asked: &Asked<'_>, queries: &[Arc<Query>]) -> ByWords {
    let deadline = asked.deadline;
    let mut places = Vec::new();
    let mut loading: Vec<Job<Result<Lists, Failure>>> = Vec::new();
    for (phrasing, query) in queries.iter().enumerate() {
        for (scope, held) in asked.held.iter().enumerate() {
            for (number, part) in held.snapshot.parts().iter().enumerate() {
                let (collection, query, part) = (Arc::clone(&held.collection), Arc::clone(query), part.clone());
                places.push(Portion {
                    site: Site { phrasing, scope: thin(scope), part: thin(number) },
                    collection: Arc::clone(&collection),
                    opened: part.clone(),
                    phrases: Arc::new(query.phrases.clone()),
                });
                let filter = asked.filter.clone();
                loading.push(Box::new(move || lists(&collection, &part, &query, filter.as_deref(), deadline)));
            }
        }
    }
    let found = queries.iter().map(|_| Gathered::EMPTY).collect();
    let mut words = ByWords { found, faults: Vec::new(), barred: Barred::new() };
    let mut loaded = Vec::new();
    for (portion, lists) in places.into_iter().zip(asked.pool.urgent(deadline, loading)) {
        let site = portion.site;
        match lists {
            Ok(Ok(lists)) => {
                words.barred.insert(site, Arc::clone(&lists.barred));
                open(&mut words, site.phrasing, lists.open);
                loaded.push(Fetched { portion, lists });
            }
            Ok(Err(Failure::Late(_))) | Err(Lost::Late) => late(&mut words, site.phrasing),
            Ok(Err(failure)) => note_failure(asked, &mut words, site, &failure),
            Err(broke) => note_fault(asked, &mut words, site, &broke),
        }
    }
    let rarities = rarities(queries, &loaded);
    score(asked, loaded, &rarities, &mut words);
    for gathered in &mut words.found {
        best_first(&mut gathered.candidates);
        gathered.candidates.truncate(GATHER);
    }
    words
}

fn open(words: &mut ByWords, phrasing: usize, rows: u64) {
    let Some(gathered) = words.found.get_mut(phrasing) else { return };
    gathered.open = gathered.open.saturating_add(rows);
}

fn late(words: &mut ByWords, phrasing: usize) {
    let Some(gathered) = words.found.get_mut(phrasing) else { return };
    gathered.whole = false;
}

fn note_failure(asked: &Asked<'_>, words: &mut ByWords, site: Site, failure: &Failure) {
    asked.wound(Some(failure));
    note_fault(asked, words, site, failure);
}

fn note_fault(asked: &Asked<'_>, words: &mut ByWords, site: Site, why: &dyn fmt::Display) {
    mark_fault(words, site.phrasing);
    let name = asked.held.get(at(site.scope)).map_or("a collection", |held| held.name.as_str());
    let note = format!("{name} was left out: {why}");
    if !words.faults.contains(&note) {
        words.faults.push(note);
    }
}

fn mark_fault(words: &mut ByWords, phrasing: usize) {
    let Some(gathered) = words.found.get_mut(phrasing) else { return };
    gathered.faulted = true;
}
fn note_cap(words: &mut ByWords, phrasing: usize) {
    if !words.faults.contains(&CAPPED.to_owned()) {
        words.faults.push(CAPPED.to_owned());
    }
    mark_fault(words, phrasing);
}
fn rarities(queries: &[Arc<Query>], loaded: &[Fetched]) -> Vec<Arc<Vec<f64>>> {
    let mut rarities = Vec::new();
    for (phrasing, query) in queries.iter().enumerate() {
        let own = || loaded.iter().filter(move |each| each.portion.site.phrasing == phrasing);
        let live = own().fold(0_u64, |sum, each| sum.saturating_add(each.lists.live));
        let holding = |term: usize| {
            own().filter_map(|each| each.lists.held.get(term)).fold(0_u64, |sum, held| sum.saturating_add(*held))
        };
        rarities.push(Arc::new((0..query.wanted.len()).map(|term| rarity(live, holding(term))).collect()));
    }
    rarities
}

fn score(asked: &Asked<'_>, loaded: Vec<Fetched>, rarities: &[Arc<Vec<f64>>], words: &mut ByWords) {
    let deadline = asked.deadline;
    let mut places = Vec::new();
    let mut scoring: Vec<Job<Result<Checked, Failure>>> = Vec::new();
    for Fetched { portion, lists } in loaded {
        if lists.allowed.is_some_and(|allowed| allowed > MOST_CHECKED) {
            note_cap(words, portion.site.phrasing);
        }
        let rarities = rarities.get(portion.site.phrasing).cloned().unwrap_or_default();
        scoring.push(scoring_job(&portion, lists, rarities, deadline));
        places.push(portion.site);
    }
    for (site, scored) in places.into_iter().zip(asked.pool.urgent(deadline, scoring)) {
        absorb(asked, words, site, scored);
    }
}

fn scoring_job(
    portion: &Portion,
    lists: Lists,
    rarities: Arc<Vec<f64>>,
    deadline: Deadline,
) -> Job<Result<Checked, Failure>> {
    let (collection, part, phrases) =
        (Arc::clone(&portion.collection), portion.opened.clone(), Arc::clone(&portion.phrases));
    Box::new(move || {
        let weighed = lists.wanted.into_iter().zip(rarities.iter());
        let wanted: Vec<Wanted> =
            weighed.filter_map(|(list, rarity)| Some(Wanted { list: list?, rarity: *rarity })).collect();
        let most = lists.allowed.map_or(GATHER, |allowed| at(allowed.min(MOST_CHECKED)));
        let scored = best(&wanted, &lists.barred, most, &mut || deadline.passed(collection.clock()));
        if phrases.is_empty() {
            return Ok(Checked { found: scored.found, whole: scored.whole });
        }
        let checked = checked(collection.io(deadline), &part, &phrases, scored.found, GATHER)?;
        Ok(Checked { whole: checked.whole && scored.whole, ..checked })
    })
}

fn absorb(asked: &Asked<'_>, words: &mut ByWords, site: Site, scored: Result<Result<Checked, Failure>, Lost>) {
    let Some(gathered) = words.found.get_mut(site.phrasing) else { return };
    match scored {
        Ok(Ok(scored)) => {
            gathered.whole &= scored.whole;
            let rows = scored.found.into_iter();
            gathered.candidates.extend(rows.map(|row| Candidate {
                score: row.score,
                scope: site.scope,
                part: site.part,
                row: row.row,
            }));
        }
        Ok(Err(Failure::Late(_))) | Err(Lost::Late) => gathered.whole = false,
        Ok(Err(failure)) => note_failure(asked, words, site, &failure),
        Err(broke) => note_fault(asked, words, site, &broke),
    }
}

fn lists(
    collection: &Collection,
    part: &Part,
    query: &Query,
    filter: Option<&Filter>,
    deadline: Deadline,
) -> Result<Lists, Failure> {
    let io = collection.io(deadline);
    let opened = &part.opened;
    let clean = part.dead.count() == 0;
    let mut barred = part.dead.as_ref().clone();
    for term in &query.unwanted {
        let list = opened.words.list(io, term)?;
        list.iter().flat_map(List::rows).for_each(|row| barred.insert(row));
    }
    let mut wanted = Vec::new();
    let mut held = Vec::new();
    for term in &query.wanted {
        let list = opened.words.list(io, term)?;
        let live = || wide(list.iter().flat_map(List::rows).filter(|row| !part.dead.contains(*row)).count());
        held.push(if clean { list.as_ref().map_or(0, |list| u64::from(list.held)) } else { live() });
        wanted.push(list);
    }
    if let Some(filter) = filter {
        bar_failing(io, opened, filter, &mut barred)?;
    }
    let allowed =
        if query.phrases.is_empty() { None } else { Some(barred_outside(io, part, &query.phrases, &mut barred)?) };
    let live = u64::from(opened.rows.count().saturating_sub(part.dead.count()));
    let open = u64::from(opened.rows.count().saturating_sub(barred.count()));
    Ok(Lists { wanted, held, barred: Arc::new(barred), live, open, allowed })
}
