use std::sync::Arc;

use sift_core::num::{thin, wide};
use sift_core::query::Query;
use sift_core::rows::RowSet;
use sift_core::score::rarity;
use sift_core::time::Deadline;
use sift_index::best::{Best, Wanted, best};
use sift_index::collection::Collection;
use sift_index::lexicon::List;
use sift_index::snapshot::{Part, Snapshot};
use sift_sched::pool::{Job, Pool};
use sift_store::failure::Failure;

pub(crate) const GATHER: usize = 200;

#[derive(Clone, Copy)]
pub(crate) struct Candidate {
    pub(crate) score: f64,
    pub(crate) part: u32,
    pub(crate) row: u32,
}

pub(crate) struct Gathered {
    pub(crate) candidates: Vec<Candidate>,
    pub(crate) whole: bool,
}

struct Lists {
    wanted: Vec<Option<List>>,
    held: Vec<u64>,
    barred: RowSet,
    live: u64,
}

pub(crate) struct Asked<'a> {
    pub(crate) pool: &'a Pool,
    pub(crate) collection: &'a Arc<Collection>,
    pub(crate) snapshot: &'a Snapshot,
    pub(crate) deadline: Deadline,
}

pub(crate) fn gathered(asked: &Asked<'_>, query: &Arc<Query>) -> Result<Gathered, Failure> {
    let (pool, deadline) = (asked.pool, asked.deadline);
    let loading = asked.snapshot.parts().iter().cloned().map(|part| {
        let (collection, query) = (Arc::clone(asked.collection), Arc::clone(query));
        let job: Job<Result<Lists, Failure>> = Box::new(move || lists(&collection, &part, &query, deadline));
        job
    });
    let mut whole = true;
    let mut loaded = Vec::new();
    for (part, lists) in pool.urgent(deadline, loading.collect()).into_iter().enumerate() {
        match lists {
            Some(Ok(lists)) => loaded.push((thin(part), lists)),
            Some(Err(Failure::Late(_))) | None => whole = false,
            Some(Err(failure)) => return Err(failure),
        }
    }
    let live: u64 = loaded.iter().map(|(_, lists)| lists.live).sum();
    let holding = |term: usize| loaded.iter().filter_map(|(_, lists)| lists.held.get(term)).sum::<u64>();
    let rarities: Arc<Vec<f64>> = Arc::new((0..query.wanted.len()).map(|term| rarity(live, holding(term))).collect());
    let scoring = loaded.into_iter().map(|(part, lists)| {
        let (collection, rarities) = (Arc::clone(asked.collection), Arc::clone(&rarities));
        let job: Job<(u32, Best)> = Box::new(move || {
            let weighed = lists.wanted.into_iter().zip(rarities.iter());
            let wanted: Vec<Wanted> =
                weighed.filter_map(|(list, rarity)| Some(Wanted { list: list?, rarity: *rarity })).collect();
            (part, best(&wanted, &lists.barred, GATHER, &mut || deadline.passed(collection.clock())))
        });
        job
    });
    let mut candidates = Vec::new();
    for scored in pool.urgent(deadline, scoring.collect()) {
        whole &= scored.as_ref().is_some_and(|(_, best)| best.whole);
        let found = scored.into_iter().flat_map(|(part, best)| best.found.into_iter().map(move |found| (part, found)));
        candidates.extend(found.map(|(part, found)| Candidate { score: found.score, part, row: found.row }));
    }
    candidates.sort_by(|one, other| {
        other.score.total_cmp(&one.score).then(one.part.cmp(&other.part)).then(one.row.cmp(&other.row))
    });
    candidates.truncate(GATHER);
    Ok(Gathered { candidates, whole })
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
