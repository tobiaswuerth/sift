use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::num::{at, thin};
use sift_core::query::Query;
use sift_core::rows::RowSet;
use sift_encode::{Urgency, vectors};
use sift_index::best::Found;
use sift_index::collection::Collection;
use sift_index::scan::{covered, nearest};
use sift_index::snapshot::Part;
use sift_index::vectors::Vectors;
use sift_sched::pool::Job;
use sift_store::failure::Failure;

use crate::answer::Encoding;
use crate::gather::{Asked, Barred, Candidate, GATHER, Gathered};
use crate::phrases::{Checked, checked};

const OTHER: &str = "meaning was left out: the vectors come from another model than the one running";

pub(crate) struct Meant {
    pub(crate) found: Vec<Gathered>,
    pub(crate) note: Option<String>,
}

struct Scanned {
    phrasing: usize,
    scope: u32,
    part: u32,
}

pub(crate) fn meant(asked: &Asked<'_>, meaning: Encoding<'_>, asked_for: &[Arc<Query>], barred: &Barred) -> Meant {
    let nothing = |note: Option<String>| Meant { found: asked_for.iter().map(|_| Gathered::EMPTY).collect(), note };
    let encoder = match meaning {
        Encoding::Off => return nothing(None),
        Encoding::Unready(why) => return nothing(Some(format!("meaning was left out: {why}"))),
        Encoding::Ready(encoder) => encoder,
    };
    let key = encoder.model().weights;
    let any = asked.held.iter().flat_map(|held| held.snapshot.parts()).any(|part| !part.vectors.is_empty());
    if !any {
        return nothing(coverage(asked, key));
    }
    if !asked.held.iter().any(|held| held.snapshot.manifest().encoder == Some(key)) {
        return nothing(Some(OTHER.to_owned()));
    }
    let tokens: Result<Vec<Vec<u32>>, String> =
        asked_for.iter().map(|query| encoder.tokens(&query.plain, true)).collect();
    // The query is waited for at most half the time left, so that what the words found can still be answered.
    let within = Urgency::Within(asked.deadline.left(asked.clock) / 2);
    let queries = tokens.and_then(|ids| vectors(encoder.as_ref(), ids, within));
    let found = queries.map(|queries| {
        let queries: Vec<Arc<Vec<f32>>> = queries.into_iter().map(Arc::new).collect();
        scanned(asked, key, &queries, (asked_for, barred))
    });
    match found {
        Ok((found, faults)) => {
            let notes: Vec<String> = faults.into_iter().chain(coverage(asked, key)).collect();
            Meant { found, note: (!notes.is_empty()).then(|| notes.join("; ")) }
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
            rows += u64::from(part.opened.lexicon.rows() - part.dead.count());
            held += if fits { u64::from(covered(&part.vectors)) } else { 0 };
        }
    }
    (held < rows).then(|| format!("meaning covers {}% of passages", held.min(rows) * 100 / rows.max(1)))
}

type Constraints<'a> = (&'a [Arc<Query>], &'a Barred);

struct Search {
    query: Arc<Vec<f32>>,
    excluded: Arc<RowSet>,
    phrases: Arc<Vec<Vec<String>>>,
}

fn job(
    asked: &Asked<'_>,
    collection: &Arc<Collection>,
    (part, vectors): (&Part, &Arc<Vectors>),
    search: Search,
) -> Job<Result<Checked, Failure>> {
    let deadline = asked.deadline;
    let (collection, part, vectors) = (Arc::clone(collection), part.clone(), Arc::clone(vectors));
    Box::new(move || {
        let mut late = || deadline.passed(collection.clock());
        let near = nearest(collection.io(deadline), &vectors, &search.query, (GATHER, &search.excluded), &mut late)?;
        let found = near.found.iter().map(|near| Found { row: near.row, score: f64::from(near.score) });
        if search.phrases.is_empty() {
            return Ok(Checked { found: found.collect(), whole: near.whole });
        }
        let checked = checked(&collection, &part, &search.phrases, found.collect(), (GATHER, deadline))?;
        Ok(Checked { whole: checked.whole && near.whole, ..checked })
    })
}

fn scanned(
    asked: &Asked<'_>,
    key: ContentHash,
    queries: &[Arc<Vec<f32>>],
    (asked_for, barred): Constraints<'_>,
) -> (Vec<Gathered>, Vec<String>) {
    let deadline = asked.deadline;
    let mut found: Vec<Gathered> = queries.iter().map(|_| Gathered::EMPTY).collect();
    let mut places = Vec::new();
    let mut jobs: Vec<Job<Result<Checked, Failure>>> = Vec::new();
    for ((phrasing, query), (gathered, words)) in queries.iter().enumerate().zip(found.iter_mut().zip(asked_for)) {
        let open = asked.filter.is_none() && words.unwanted.is_empty() && words.phrases.is_empty();
        let phrases = Arc::new(words.phrases.clone());
        let fitting = asked.held.iter().enumerate().filter(|(_, held)| held.snapshot.manifest().encoder == Some(key));
        for (scope, held) in fitting {
            for (number, part) in held.snapshot.parts().iter().enumerate() {
                let excluded = match barred.get(&(phrasing, thin(scope), thin(number))) {
                    Some(rows) => Arc::clone(rows),
                    None if open => Arc::clone(&part.dead),
                    None => {
                        gathered.whole &= part.vectors.is_empty();
                        continue;
                    }
                };
                for vectors in &part.vectors {
                    let search = Search {
                        query: Arc::clone(query),
                        excluded: Arc::clone(&excluded),
                        phrases: Arc::clone(&phrases),
                    };
                    places.push(Scanned { phrasing, scope: thin(scope), part: thin(number) });
                    jobs.push(job(asked, &held.collection, (part, vectors), search));
                }
            }
        }
    }
    let faults = taken(asked, places.into_iter().zip(asked.pool.urgent(deadline, jobs)), &mut found);
    for gathered in &mut found {
        let candidates = &mut gathered.candidates;
        candidates.sort_by(|one, other| other.score.total_cmp(&one.score).then(one.place().cmp(&other.place())));
        candidates.truncate(GATHER);
    }
    (found, faults)
}

/// Adds each part's nearest rows to its phrasing's candidates; a part that failed leaves its collection's meaning
/// out with a note, and the other collections answer.
fn taken(
    asked: &Asked<'_>,
    answers: impl Iterator<Item = (Scanned, Option<Result<Checked, Failure>>)>,
    found: &mut [Gathered],
) -> Vec<String> {
    let mut faults = Vec::new();
    for (place, answered) in answers {
        let Some(gathered) = found.get_mut(place.phrasing) else { continue };
        match answered {
            Some(Ok(checked)) => {
                gathered.whole &= checked.whole;
                let (scope, part) = (place.scope, place.part);
                let rows = checked.found.into_iter();
                gathered.candidates.extend(rows.map(|row| Candidate { score: row.score, scope, part, row: row.row }));
            }
            Some(Err(Failure::Late(_))) | None => gathered.whole = false,
            Some(Err(failure)) => {
                let name = asked.held.get(at(place.scope)).map_or("a collection", |held| held.name.as_str());
                faults.push(format!("the meaning of {name} is left out where it reads {failure}"));
            }
        }
    }
    faults.sort_unstable();
    faults.dedup();
    faults
}
