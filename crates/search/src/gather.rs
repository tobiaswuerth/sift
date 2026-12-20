use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use sift_core::filter::Filter;
use sift_core::held::locked;
use sift_core::num::{at, thin};
use sift_core::query::Query;
use sift_core::rows::RowSet;
use sift_core::score::rarity;
use sift_core::time::{Clock, Deadline};
use sift_encode::Urgency;
use sift_index::best::{Seeking, Wanted, best_read};
use sift_index::collection::Collection;
use sift_index::snapshot::{Part, Snapshot};
use sift_index::words::{List, Survey};
use sift_sched::pool::{Job, Lost, Pool};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::answer::Scope;
use crate::filters::failing;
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
    pub(crate) survey: Arc<Survey>,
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
        Self {
            pool,
            held: held.collect(),
            clock,
            deadline,
            filter: filter.map(Arc::new),
            survey: Arc::default(),
            wounds: Mutex::default(),
        }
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

struct PartPlace {
    scope: u32,
    part: u32,
    collection: Arc<Collection>,
    opened: Part,
    queries: Arc<Vec<Arc<Query>>>,
}

type Loading = Vec<Job<Vec<Result<Lists, Failure>>>>;

struct Fetched {
    portion: Portion,
    lists: Lists,
}

pub(crate) fn gathered(asked: &Asked<'_>, queries: &[Arc<Query>]) -> ByWords {
    let mut placements = Vec::new();
    let loading = prepare(asked, queries, &mut placements);
    let found = queries.iter().map(|_| Gathered::EMPTY).collect();
    let (mut words, mut loaded) = (ByWords { found, faults: Vec::new(), barred: Barred::new() }, Vec::new());
    let answers = asked.pool.urgent(asked.deadline, loading);
    for (placement, answer) in placements.into_iter().zip(answers) {
        take_part(asked, &placement, answer, &mut words, &mut loaded);
    }
    let rarities = rarities(queries, &loaded);
    score(asked, loaded, &rarities, &mut words);
    for gathered in &mut words.found {
        best_first(&mut gathered.candidates);
        gathered.candidates.truncate(GATHER);
    }
    words
}

fn prepare(asked: &Asked<'_>, queries: &[Arc<Query>], placements: &mut Vec<PartPlace>) -> Loading {
    let shared: Arc<Vec<Arc<Query>>> = Arc::new(queries.to_vec());
    let mut loading: Loading = Vec::new();
    for (scope, held) in asked.held.iter().enumerate() {
        for (number, part) in held.snapshot.parts().iter().enumerate() {
            let placement = PartPlace {
                scope: thin(scope),
                part: thin(number),
                collection: Arc::clone(&held.collection),
                opened: part.clone(),
                queries: Arc::clone(&shared),
            };
            let (collection, opened, shared) =
                (Arc::clone(&placement.collection), placement.opened.clone(), Arc::clone(&shared));
            let (filter, survey, deadline) = (asked.filter.clone(), Arc::clone(&asked.survey), asked.deadline);
            loading.push(Box::new(move || {
                let io = collection.io(deadline);
                let failed = filter.as_deref().map(|filter| failing(io, &opened.opened, filter, survey.as_ref()));
                shared
                    .iter()
                    .map(|query| lists(io, &opened, query.as_ref(), failed.as_ref(), survey.as_ref()))
                    .collect()
            }));
            placements.push(placement);
        }
    }
    loading
}

fn take_part(
    asked: &Asked<'_>,
    placement: &PartPlace,
    answer: Result<Vec<Result<Lists, Failure>>, Lost>,
    words: &mut ByWords,
    loaded: &mut Vec<Fetched>,
) {
    match answer {
        Ok(each) => {
            for ((phrasing, query), result) in placement.queries.iter().enumerate().zip(each) {
                let site = Site { phrasing, scope: placement.scope, part: placement.part };
                match result {
                    Ok(lists) => {
                        words.barred.insert(site, Arc::clone(&lists.barred));
                        open(words, phrasing, lists.open);
                        let portion = Portion {
                            site,
                            collection: Arc::clone(&placement.collection),
                            opened: placement.opened.clone(),
                            phrases: Arc::new(query.phrases.clone()),
                        };
                        loaded.push(Fetched { portion, lists });
                    }
                    Err(Failure::Late(_)) => late(words, phrasing),
                    Err(failure) => note_failure(asked, words, site, &failure),
                }
            }
        }
        Err(Lost::Late) => (0..placement.queries.len()).for_each(|phrasing| late(words, phrasing)),
        Err(broke) => (0..placement.queries.len()).for_each(|phrasing| {
            let site = Site { phrasing, scope: placement.scope, part: placement.part };
            note_fault(asked, words, site, &broke);
        }),
    }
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
    let (mut places, mut scoring) = (Vec::new(), Vec::<Job<Result<Checked, Failure>>>::new());
    for Fetched { portion, lists } in loaded {
        if lists.allowed.is_some_and(|allowed| allowed > MOST_CHECKED) {
            note_cap(words, portion.site.phrasing);
        }
        let rarities = rarities.get(portion.site.phrasing).cloned().unwrap_or_default();
        scoring.push(scoring_job(&portion, lists, rarities, deadline, Arc::clone(&asked.survey)));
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
    survey: Arc<Survey>,
) -> Job<Result<Checked, Failure>> {
    let (collection, part, phrases) =
        (Arc::clone(&portion.collection), portion.opened.clone(), Arc::clone(&portion.phrases));
    Box::new(move || {
        let weighed = lists.wanted.into_iter().zip(rarities.iter());
        let wanted: Vec<Wanted> =
            weighed.filter_map(|(list, rarity)| Some(Wanted { list: list?, rarity: *rarity })).collect();
        let most = lists.allowed.map_or(GATHER, |allowed| at(allowed.min(MOST_CHECKED)));
        let seeking = Seeking { io: collection.io(deadline), survey: survey.as_ref() };
        let mut late = || deadline.passed(collection.clock());
        let scored = best_read(&seeking, &wanted, &lists.barred, most, &mut late)?;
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
    io: Io<'_>,
    part: &Part,
    query: &Query,
    failed: Option<&Result<RowSet, Failure>>,
    survey: &Survey,
) -> Result<Lists, Failure> {
    let opened = &part.opened;
    let clean = part.dead.count() == 0;
    let mut barred = part.dead.as_ref().clone();
    for term in &query.unwanted {
        let list = opened.words.list_counted(io, term, survey)?;
        list.iter().flat_map(List::rows).for_each(|row| barred.insert(row));
    }
    let (mut wanted, mut held) = (Vec::new(), Vec::new());
    for term in &query.wanted {
        let list = opened.words.bounds(io, term, survey)?;
        let live = list.as_ref().map_or(Ok(0_u64), |list| {
            if clean { Ok(u64::from(list.held)) } else { list.live(io, &part.dead, survey).map(u64::from) }
        })?;
        held.push(live);
        wanted.push(list);
    }
    if let Some(failed) = failed {
        let failing = failed.as_ref().map_err(Clone::clone)?;
        barred.join(failing);
    }
    let allowed =
        if query.phrases.is_empty() { None } else { Some(barred_outside(io, part, &query.phrases, &mut barred)?) };
    let live = u64::from(opened.rows.count().saturating_sub(part.dead.count()));
    let open = u64::from(opened.rows.count().saturating_sub(barred.count()));
    Ok(Lists { wanted, held, barred: Arc::new(barred), live, open, allowed })
}
