use std::collections::HashMap;
use std::sync::Arc;

use sift_core::filter::Filter;
use sift_core::num::{at, thin};
use sift_core::query::Query;
use sift_core::rows::{RowSet, complement};
use sift_core::score::rarity;
use sift_index::best::Wanted;
use sift_index::collection::Collection;
use sift_index::snapshot::Part;
use sift_index::words::{List, Survey};
use sift_sched::pool::{Job, Lost};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::asked::Asked;
use crate::filters::failing;
use crate::phrases::Quotes;
use crate::proving::{Decided, Scored, scored};
use crate::scoring::{Depth, Scorable, Unscored};
use crate::side_by_side::{HeldTogether, QuotedWords};

pub(crate) const GATHER: usize = 200;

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
    pub(crate) open: u64,
    pub(crate) faulted: bool,
}

impl Gathered {
    pub(crate) const EMPTY: Self = Self { candidates: Vec::new(), open: 0, faulted: false };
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
    pub(crate) barred: Barred,
}

struct Lists {
    wanted: Vec<Option<List>>,
    held: Vec<u64>,
    words: QuotedWords,
    barred: Arc<RowSet>,
    live: u64,
    open: u64,
}

struct Portion {
    site: Site,
    collection: Arc<Collection>,
    opened: Part,
    query: Arc<Query>,
}

struct PartPlace {
    scope: u32,
    part: u32,
    collection: Arc<Collection>,
    opened: Part,
    queries: Arc<Vec<Arc<Query>>>,
}

type PartLists = Vec<Result<Lists, Failure>>;
type Loading = Vec<Job<PartLists>>;

struct Fetched {
    portion: Portion,
    lists: Lists,
}

pub(crate) fn gathered(
    asked: &Asked<'_>,
    queries: &[Arc<Query>],
    filter: Option<&Arc<Filter>>,
    most: usize,
) -> ByWords {
    let mut placements = Vec::new();
    let loading = prepare(asked, queries, filter, &mut placements);
    let found = queries.iter().map(|_| Gathered::EMPTY).collect();
    let (mut words, mut loaded) = (ByWords { found, barred: Barred::new() }, Vec::new());
    let answers = asked.pool.urgent(loading);
    for (placement, answer) in placements.into_iter().zip(answers) {
        take_part(asked, &placement, answer, &mut words, &mut loaded);
    }
    let rarities = rarities(queries, &loaded);
    score(asked, loaded, &rarities, &mut words, most);
    for gathered in &mut words.found {
        best_first(&mut gathered.candidates);
        gathered.candidates.truncate(most);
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
                let io = collection.working();
                let failed = filter.as_deref().map(|filter| failing(io, &opened.opened, filter));
                let listing = ListReading { io, part: &opened, failed, survey: survey.as_ref() };
                shared.iter().map(|query| lists(&listing, query.as_ref())).collect()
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
                    Ok(lists) => {
                        words.barred.insert(site, Arc::clone(&lists.barred));
                        open(words, phrasing, lists.open);
                        let portion = Portion {
                            site,
                            collection: Arc::clone(&placement.collection),
                            opened: placement.opened.clone(),
                            query: Arc::clone(query),
                        };
                        loaded.push(Fetched { portion, lists });
                    }
                    Err(failure) => note_unread(asked, words, site, &failure),
                }
            }
        }
        Err(Lost::Broke(_)) => (0..placement.queries.len()).for_each(|phrasing| {
            note_break(asked, words, Site { phrasing, scope: placement.scope, part: placement.part });
        }),
    }
}

fn open(words: &mut ByWords, phrasing: usize, rows: u64) {
    let Some(gathered) = words.found.get_mut(phrasing) else { return };
    gathered.open = gathered.open.saturating_add(rows);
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

fn score(asked: &Asked<'_>, mut loaded: Vec<Fetched>, rarities: &[Arc<Vec<f64>>], words: &mut ByWords, most: usize) {
    let (mut sites, mut listings) = (Vec::new(), Vec::new());
    loaded.sort_by_key(|fetched| fetched.portion.site.phrasing);
    for Fetched { portion, lists } in loaded {
        let rarities = rarities.get(portion.site.phrasing).cloned().unwrap_or_default();
        let weighed = lists.wanted.into_iter().zip(rarities.iter());
        listings.push(Arc::new(Scorable {
            phrasing: portion.site.phrasing,
            collection: portion.collection,
            part: portion.opened,
            query: portion.query,
            wanted: weighed.filter_map(|(list, rarity)| Some(Wanted { list: list?, rarity: *rarity })).collect(),
            words: lists.words,
            barred: lists.barred,
            survey: Arc::clone(&asked.survey),
        }));
        sites.push(portion.site);
    }
    let depth = Depth { first: at(asked.phrase_checks), most };
    for (site, found) in sites.into_iter().zip(scored(asked.pool, &listings, depth)) {
        absorb(asked, words, site, found);
    }
}

fn absorb(asked: &Asked<'_>, words: &mut ByWords, site: Site, scored: Scored) {
    let Some(gathered) = words.found.get_mut(site.phrasing) else { return };
    match scored {
        Ok(Decided { found, barred }) => {
            words.barred.extend(barred.map(|barred| (site, barred)));
            let rows = found.into_iter();
            gathered.candidates.extend(rows.map(|row| Candidate {
                score: row.score,
                scope: site.scope,
                part: site.part,
                row: row.row,
            }));
        }
        Err(Unscored::Unread(failure)) => note_unread(asked, words, site, &failure),
        Err(Unscored::Broke) => note_break(asked, words, site),
    }
}

struct ListReading<'a> {
    io: Io<'a>,
    part: &'a Part,
    failed: Option<Result<RowSet, Failure>>,
    survey: &'a Survey,
}

struct Bounded {
    wanted: Vec<Option<List>>,
    held: Vec<u64>,
}

fn bounded(listing: &ListReading<'_>, query: &Query) -> Result<Bounded, Failure> {
    let ListReading { io, part, survey, .. } = *listing;
    let mut bounded = Bounded { wanted: Vec::new(), held: Vec::new() };
    for term in &query.wanted {
        let list = part.opened.words.bounds(io, term, survey)?;
        let live = match &list {
            None => 0,
            Some(list) if part.dead.count() == 0 => list.held,
            Some(list) => list.live(io, &part.dead, survey)?,
        };
        bounded.held.push(u64::from(live));
        bounded.wanted.push(list);
    }
    Ok(bounded)
}

fn without(listing: &ListReading<'_>, query: &Query) -> Result<RowSet, Failure> {
    let ListReading { io, part, survey, .. } = *listing;
    let mut barred = part.dead.as_ref().clone();
    for term in &query.unwanted {
        let list = part.opened.words.list_counted(io, term, survey)?;
        list.iter().flat_map(List::rows).for_each(|row| barred.insert(row));
    }
    Ok(barred)
}

fn lists(listing: &ListReading<'_>, query: &Query) -> Result<Lists, Failure> {
    let ListReading { io, part, survey, .. } = *listing;
    let opened = &part.opened;
    let live = u64::from(opened.rows.count().saturating_sub(part.dead.count()));
    if query.unwanted.is_empty() && listing.failed.is_none() && query.required().is_empty() {
        let Bounded { wanted, held } = bounded(listing, query)?;
        let words = QuotedWords::default();
        return Ok(Lists { wanted, held, words, barred: Arc::clone(&part.dead), live, open: live });
    }
    let mut barred = without(listing, query)?;
    let Bounded { wanted, held } = bounded(listing, query)?;
    if let Some(failed) = &listing.failed {
        barred.join(failed.as_ref().map_err(Clone::clone)?);
    }
    let mut words = QuotedWords::default();
    if !query.required().is_empty() {
        let together = HeldTogether::among(&Quotes { io, part, query, survey }, complement(&barred))?;
        (words, barred) = (together.words, complement(&together.rows));
    }
    let open = u64::from(opened.rows.count().saturating_sub(barred.count()));
    Ok(Lists { wanted, held, words, barred: Arc::new(barred), live, open })
}
