use std::fmt;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::num::{at, thin};
use sift_core::query::Query;
use sift_core::rows::RowSet;
use sift_encode::{Encoder, WorkerFault, vectors};
use sift_index::best::Found;
use sift_index::collection::Collection;
use sift_index::scan::{Sought, covered, nearest};
use sift_index::snapshot::Part;
use sift_index::vectors::Vectors;
use sift_sched::pool::{Job, Lost};
use sift_store::failure::Failure;

use crate::answer::Offer;
use crate::gather::{Asked, Barred, Candidate, GATHER, Gathered, Pinned, Site, best_first};
use crate::phrases::{Checked, checked};

const OTHER: &str = "meaning was left out: the vectors come from another model than the one running";

pub(crate) struct Meant {
    pub(crate) found: Vec<Gathered>,
    pub(crate) note: Option<String>,
}

pub(crate) fn meant(
    asked: &Asked<'_>,
    meaning: &Offer<dyn Encoder>,
    asked_for: &[Arc<Query>],
    barred: &Barred,
) -> Meant {
    let nothing = |note: Option<String>| Meant { found: asked_for.iter().map(|_| Gathered::EMPTY).collect(), note };
    let encoder = match meaning {
        Offer::Off => return nothing(None),
        Offer::Unready(why) => return nothing(Some(format!("meaning was left out: {why}"))),
        Offer::Ready(encoder) => encoder,
    };
    let key = encoder.model().weights;
    let any = asked.held.iter().flat_map(|held| held.snapshot.parts()).any(|part| !part.vectors.is_empty());
    if !any {
        return nothing(coverage(asked, key));
    }
    if !asked.held.iter().any(|held| held.snapshot.manifest().encoder == Some(key)) {
        return nothing(Some(OTHER.to_owned()));
    }
    let tokens: Result<Vec<Vec<u32>>, WorkerFault> =
        asked_for.iter().map(|query| encoder.tokens(&query.plain, true)).collect();
    let queries = tokens.and_then(|ids| vectors(encoder.as_ref(), ids, asked.urgency()));
    let found = queries.map(|queries| {
        let queries: Vec<Arc<Vec<f32>>> = queries.into_iter().map(Arc::new).collect();
        scanned(asked, key, &queries, asked_for, barred)
    });
    match found {
        Ok(scanning) => {
            let notes: Vec<String> = scanning.faults.into_iter().chain(coverage(asked, key)).collect();
            Meant { found: scanning.found, note: (!notes.is_empty()).then(|| notes.join("; ")) }
        }
        Err(reason) => nothing(Some(format!("meaning was left out: {reason}"))),
    }
}

fn coverage(asked: &Asked<'_>, key: ContentHash) -> Option<String> {
    let mut rows = 0_u64;
    let mut held = 0_u64;
    for scope in &asked.held {
        let fits = scope.snapshot.manifest().encoder == Some(key);
        for part in scope.snapshot.parts() {
            rows = rows.saturating_add(u64::from(part.opened.rows.count().saturating_sub(part.dead.count())));
            held = held.saturating_add(if fits { u64::from(covered(&part.vectors)) } else { 0 });
        }
    }
    let percent = held.min(rows).saturating_mul(100).checked_div(rows).unwrap_or(0);
    (held < rows).then(|| format!("meaning covers {percent}% of passages"))
}

struct Search {
    query: Arc<Vec<f32>>,
    excluded: Arc<RowSet>,
    phrases: Arc<Vec<Vec<String>>>,
}

fn job(
    asked: &Asked<'_>,
    collection: &Arc<Collection>,
    part: &Part,
    vectors: &Arc<Vectors>,
    search: Search,
) -> Job<Result<Checked, Failure>> {
    let deadline = asked.deadline;
    let (collection, part, vectors) = (Arc::clone(collection), part.clone(), Arc::clone(vectors));
    Box::new(move || {
        let mut late = || deadline.passed(collection.clock());
        let sought = Sought { query: &search.query, keep: GATHER, barred: &search.excluded };
        let near = nearest(collection.io(deadline), &vectors, &sought, &mut late)?;
        let found = near.found.iter().map(|near| Found { row: near.row, score: f64::from(near.score) });
        if search.phrases.is_empty() {
            return Ok(Checked { found: found.collect(), whole: near.whole });
        }
        let checked = checked(collection.io(deadline), &part, &search.phrases, found.collect(), GATHER)?;
        Ok(Checked { whole: checked.whole && near.whole, ..checked })
    })
}

struct Scanning {
    found: Vec<Gathered>,
    faults: Vec<String>,
}

struct Phrasing<'a> {
    index: usize,
    query: &'a Arc<Vec<f32>>,
    phrases: Arc<Vec<Vec<String>>>,
    open: bool,
}

struct Shard<'a> {
    site: Site,
    held: &'a Pinned,
    part: &'a Part,
    excluded: Arc<RowSet>,
}

#[derive(Default)]
struct Batch {
    sites: Vec<Site>,
    jobs: Vec<Job<Result<Checked, Failure>>>,
}

struct Sweep<'a, 'b> {
    asked: &'a Asked<'b>,
    key: ContentHash,
    barred: &'a Barred,
}

impl Sweep<'_, '_> {
    fn phrasing(&self, which: &Phrasing<'_>, gathered: &mut Gathered, batch: &mut Batch) {
        let fitting = self.asked.held.iter().enumerate();
        let fitting = fitting.filter(|(_, held)| held.snapshot.manifest().encoder == Some(self.key));
        let parts = fitting.flat_map(|(scope, held)| {
            let numbered = held.snapshot.parts().iter().enumerate();
            numbered.map(move |(number, part)| {
                (Site { phrasing: which.index, scope: thin(scope), part: thin(number) }, held, part)
            })
        });
        for (site, held, part) in parts {
            let Some(excluded) = self.excluded(which, site, part, gathered) else { continue };
            self.queue(which, &Shard { site, held, part, excluded }, batch);
        }
    }

    fn excluded(&self, which: &Phrasing<'_>, site: Site, part: &Part, gathered: &mut Gathered) -> Option<Arc<RowSet>> {
        match self.barred.get(&site) {
            Some(rows) => Some(Arc::clone(rows)),
            None if which.open => Some(Arc::clone(&part.dead)),
            None => {
                gathered.whole &= part.vectors.is_empty();
                None
            }
        }
    }

    fn queue(&self, which: &Phrasing<'_>, target: &Shard<'_>, batch: &mut Batch) {
        for vectors in &target.part.vectors {
            let search = Search {
                query: Arc::clone(which.query),
                excluded: Arc::clone(&target.excluded),
                phrases: Arc::clone(&which.phrases),
            };
            batch.sites.push(target.site);
            batch.jobs.push(job(self.asked, &target.held.collection, target.part, vectors, search));
        }
    }
}

fn scanned(
    asked: &Asked<'_>,
    key: ContentHash,
    queries: &[Arc<Vec<f32>>],
    asked_for: &[Arc<Query>],
    barred: &Barred,
) -> Scanning {
    let mut found: Vec<Gathered> = queries.iter().map(|_| Gathered::EMPTY).collect();
    let (mut batch, plan) = (Batch::default(), Sweep { asked, key, barred });
    for (index, ((query, words), gathered)) in queries.iter().zip(asked_for).zip(found.iter_mut()).enumerate() {
        let open = asked.filter.is_none() && words.unwanted.is_empty() && words.phrases.is_empty();
        plan.phrasing(&Phrasing { index, query, phrases: Arc::new(words.phrases.clone()), open }, gathered, &mut batch);
    }
    let answers = asked.pool.urgent(asked.deadline, batch.jobs);
    let faults = taken(asked, &batch.sites, answers, &mut found);
    for gathered in &mut found {
        let candidates = &mut gathered.candidates;
        best_first(candidates);
        candidates.truncate(GATHER);
    }
    Scanning { found, faults }
}

fn unread(asked: &Asked<'_>, site: &Site, why: &dyn fmt::Display) -> String {
    let name = asked.held.get(at(site.scope)).map_or("a collection", |held| held.name.as_str());
    format!("the meaning of {name} is left out where it reads {why}")
}

fn taken(
    asked: &Asked<'_>,
    sites: &[Site],
    answers: Vec<Result<Result<Checked, Failure>, Lost>>,
    found: &mut [Gathered],
) -> Vec<String> {
    let mut faults = Vec::new();
    for (site, answered) in sites.iter().zip(answers) {
        let Some(gathered) = found.get_mut(site.phrasing) else { continue };
        match answered {
            Ok(Ok(checked)) => {
                gathered.whole &= checked.whole;
                let rows = checked.found.into_iter();
                let (scope, part) = (site.scope, site.part);
                gathered.candidates.extend(rows.map(|row| Candidate { score: row.score, scope, part, row: row.row }));
            }
            Ok(Err(Failure::Late(_))) | Err(Lost::Late) => gathered.whole = false,
            Ok(Err(failure)) => {
                asked.wound(Some(&failure));
                faults.push(unread(asked, site, &failure));
            }
            Err(broke) => faults.push(unread(asked, site, &broke)),
        }
    }
    faults.sort_unstable();
    faults.dedup();
    faults
}
