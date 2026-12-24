use std::collections::HashMap;
use std::sync::Arc;

use sift_core::filter::Filter;
use sift_core::num::{at, thin};
use sift_core::query::Query;
use sift_core::rows::RowSet;
use sift_core::score::rarity;
use sift_core::time::Deadline;
use sift_index::best::{Seeking, Wanted, best_read};
use sift_index::collection::Collection;
use sift_index::snapshot::Part;
use sift_index::words::{List, Survey};
use sift_sched::pool::{Job, Lost};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::asked::{Asked, end_of_leg, halfway};
use crate::filters::failing;
use crate::phrases::{Checked, Quotes, barred_outside, checked};

pub(crate) const GATHER: usize = 200;
const LISTS_BETWEEN_LOOKS: usize = 64;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Site {
    pub(crate) phrasing: usize,
    pub(crate) scope: u32,
    pub(crate) part: u32,
}

pub(crate) type Barred = HashMap<Site, Arc<RowSet>>;

pub(crate) struct ByWords {
    pub(crate) found: Vec<Gathered>,
    pub(crate) capped: bool,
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

type PartLists = Vec<Result<Option<Lists>, Failure>>;
type Loading = Vec<Job<PartLists>>;

struct Fetched {
    portion: Portion,
    lists: Lists,
}

pub(crate) fn gathered(asked: &Asked<'_>, queries: &[Arc<Query>], filter: Option<&Arc<Filter>>) -> ByWords {
    let mut placements = Vec::new();
    let loading = prepare(asked, queries, filter, &mut placements);
    let found = queries.iter().map(|_| Gathered::EMPTY).collect();
    let (mut words, mut loaded) = (ByWords { found, capped: false, barred: Barred::new() }, Vec::new());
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

fn prepare(
    asked: &Asked<'_>,
    queries: &[Arc<Query>],
    filter: Option<&Arc<Filter>>,
    placements: &mut Vec<PartPlace>,
) -> Loading {
    let shared: Arc<Vec<Arc<Query>>> = Arc::new(queries.to_vec());
    let until = halfway(asked.clock, asked.deadline);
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
            let (filter, survey) = (filter.cloned(), Arc::clone(&asked.survey));
            loading.push(Box::new(move || {
                let io = collection.io(until);
                let failed = filter.as_deref().map(|filter| failing(io, &opened.opened, filter));
                let mut late = || until.passed(collection.clock());
                let mut listing = ListReading { io, part: &opened, failed, survey: survey.as_ref(), late: &mut late };
                shared.iter().map(|query| lists(&mut listing, query.as_ref())).collect()
            }));
            placements.push(placement);
        }
    }
    loading
}

fn take_part(
    asked: &Asked<'_>,
    placement: &PartPlace,
    answer: Result<PartLists, Lost>,
    words: &mut ByWords,
    loaded: &mut Vec<Fetched>,
) {
    match answer {
        Ok(each) => {
            for ((phrasing, query), result) in placement.queries.iter().enumerate().zip(each) {
                let site = Site { phrasing, scope: placement.scope, part: placement.part };
                match result {
                    Ok(Some(lists)) => {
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
                    Ok(None) | Err(Failure::Late(_)) => late(words, phrasing),
                    Err(failure) => note_unread(asked, words, site, &failure),
                }
            }
        }
        Err(Lost::Late) => (0..placement.queries.len()).for_each(|phrasing| late(words, phrasing)),
        Err(Lost::Broke(_)) => (0..placement.queries.len()).for_each(|phrasing| {
            note_break(asked, words, Site { phrasing, scope: placement.scope, part: placement.part });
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

fn note_unread(asked: &Asked<'_>, words: &mut ByWords, site: Site, failure: &Failure) {
    asked.note_unread(site.scope, failure);
    mark_fault(words, site.phrasing);
}

fn note_break(asked: &Asked<'_>, words: &mut ByWords, site: Site) {
    asked.note_break(site.scope);
    mark_fault(words, site.phrasing);
}

fn mark_fault(words: &mut ByWords, phrasing: usize) {
    let Some(gathered) = words.found.get_mut(phrasing) else { return };
    gathered.faulted = true;
}

fn note_cap(words: &mut ByWords, phrasing: usize) {
    words.capped = true;
    mark_fault(words, phrasing);
}

struct Occurrences {
    live: u64,
    held: Vec<u64>,
}

fn rarities(queries: &[Arc<Query>], loaded: &[Fetched]) -> Vec<Arc<Vec<f64>>> {
    let mut counted: Vec<Occurrences> =
        queries.iter().map(|query| Occurrences { live: 0, held: vec![0; query.wanted.len()] }).collect();
    for Fetched { portion, lists } in loaded {
        let Some(own) = counted.get_mut(portion.site.phrasing) else { continue };
        own.live = own.live.saturating_add(lists.live);
        for (sum, held) in own.held.iter_mut().zip(&lists.held) {
            *sum = sum.saturating_add(*held);
        }
    }
    let rare = |own: &Occurrences| own.held.iter().map(|held| rarity(own.live, *held)).collect();
    counted.iter().map(|own| Arc::new(rare(own))).collect()
}

fn score(asked: &Asked<'_>, loaded: Vec<Fetched>, rarities: &[Arc<Vec<f64>>], words: &mut ByWords) {
    let until = end_of_leg(asked);
    let (mut places, mut scoring) = (Vec::new(), Vec::<Job<Result<Checked, Failure>>>::new());
    for Fetched { portion, mut lists } in loaded {
        if lists.allowed.is_some_and(|allowed| allowed > asked.phrase_checks) {
            note_cap(words, portion.site.phrasing);
            lists.allowed = Some(asked.phrase_checks);
        }
        let rarities = rarities.get(portion.site.phrasing).cloned().unwrap_or_default();
        scoring.push(scoring_job(&portion, lists, rarities, until, Arc::clone(&asked.survey)));
        places.push(portion.site);
    }
    for (site, scored) in places.into_iter().zip(asked.pool.urgent(asked.deadline, scoring)) {
        absorb(asked, words, site, scored);
    }
}

fn scoring_job(
    portion: &Portion,
    lists: Lists,
    rarities: Arc<Vec<f64>>,
    until: Deadline,
    survey: Arc<Survey>,
) -> Job<Result<Checked, Failure>> {
    let (collection, part, phrases) =
        (Arc::clone(&portion.collection), portion.opened.clone(), Arc::clone(&portion.phrases));
    Box::new(move || {
        let weighed = lists.wanted.into_iter().zip(rarities.iter());
        let wanted: Vec<Wanted> =
            weighed.filter_map(|(list, rarity)| Some(Wanted { list: list?, rarity: *rarity })).collect();
        let most = lists.allowed.map_or(GATHER, at);
        let clock = collection.clock();
        let seeking = Seeking { io: collection.io(until), survey: survey.as_ref() };
        let scoring = if phrases.is_empty() { until } else { halfway(clock, until) };
        let mut late = || scoring.passed(clock);
        let scored = best_read(&seeking, &wanted, &lists.barred, most, &mut late)?;
        if phrases.is_empty() {
            return Ok(Checked { found: scored.found, whole: scored.whole });
        }
        let quotes = Quotes { io: collection.io(until), part: &part, phrases: &phrases, most: GATHER };
        let checked = checked(&quotes, scored.found, &mut || until.passed(clock))?;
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
        Ok(Err(failure)) => note_unread(asked, words, site, &failure),
        Err(Lost::Broke(_)) => note_break(asked, words, site),
    }
}

struct ListReading<'a> {
    io: Io<'a>,
    part: &'a Part,
    failed: Option<Result<RowSet, Failure>>,
    survey: &'a Survey,
    late: &'a mut dyn FnMut() -> bool,
}

struct Bounded {
    wanted: Vec<Option<List>>,
    held: Vec<u64>,
}

fn bounded(listing: &mut ListReading<'_>, query: &Query) -> Result<Option<Bounded>, Failure> {
    let ListReading { io, part, survey, .. } = *listing;
    let mut bounded = Bounded { wanted: Vec::new(), held: Vec::new() };
    for (number, term) in query.wanted.iter().enumerate() {
        if number > 0 && number.is_multiple_of(LISTS_BETWEEN_LOOKS) && (listing.late)() {
            return Ok(None);
        }
        let list = part.opened.words.bounds(io, term, survey)?;
        let live = match &list {
            None => 0,
            Some(list) if part.dead.count() == 0 => list.held,
            Some(list) => list.live(io, &part.dead, survey)?,
        };
        bounded.held.push(u64::from(live));
        bounded.wanted.push(list);
    }
    Ok(Some(bounded))
}

fn without(listing: &mut ListReading<'_>, query: &Query) -> Result<Option<RowSet>, Failure> {
    let ListReading { io, part, survey, .. } = *listing;
    let mut barred = part.dead.as_ref().clone();
    for (number, term) in query.unwanted.iter().enumerate() {
        if number > 0 && (listing.late)() {
            return Ok(None);
        }
        let list = part.opened.words.list_counted(io, term, survey)?;
        list.iter().flat_map(List::rows).for_each(|row| barred.insert(row));
    }
    Ok(Some(barred))
}

fn lists(listing: &mut ListReading<'_>, query: &Query) -> Result<Option<Lists>, Failure> {
    let ListReading { io, part, .. } = *listing;
    let opened = &part.opened;
    let live = u64::from(opened.rows.count().saturating_sub(part.dead.count()));
    if query.unwanted.is_empty() && listing.failed.is_none() && query.phrases.is_empty() {
        let bounded = bounded(listing, query)?;
        let barred = Arc::clone(&part.dead);
        return Ok(bounded.map(|Bounded { wanted, held }| Lists {
            wanted,
            held,
            barred,
            live,
            open: live,
            allowed: None,
        }));
    }
    let Some(mut barred) = without(listing, query)? else { return Ok(None) };
    let Some(Bounded { wanted, held }) = bounded(listing, query)? else { return Ok(None) };
    if let Some(failed) = &listing.failed {
        barred.join(failed.as_ref().map_err(Clone::clone)?);
    }
    let mut allowed = None;
    if !query.phrases.is_empty() {
        allowed = barred_outside(io, part, &query.phrases, &mut barred, listing.late)?;
        if allowed.is_none() {
            return Ok(None);
        }
    }
    let open = u64::from(opened.rows.count().saturating_sub(barred.count()));
    Ok(Some(Lists { wanted, held, barred: Arc::new(barred), live, open, allowed }))
}
