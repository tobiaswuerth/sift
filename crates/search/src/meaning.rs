use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::num::thin;
use sift_encode::{Encoder, vectors};
use sift_index::scan::{Nearest, covered, nearest};
use sift_sched::pool::Job;
use sift_store::failure::Failure;

use crate::gather::{Asked, Candidate, GATHER, Gathered};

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

pub(crate) fn meant(asked: &Asked<'_>, encoder: Result<&Arc<dyn Encoder>, &str>, texts: &[String]) -> Meant {
    let nothing = |note: Option<String>| Meant { found: texts.iter().map(|_| Gathered::EMPTY).collect(), note };
    let any = asked.held.iter().flat_map(|held| held.snapshot.parts()).any(|part| !part.vectors.is_empty());
    if !any {
        return nothing(None);
    }
    let encoder = match encoder {
        Ok(encoder) => encoder,
        Err(why) => return nothing(Some(format!("meaning was left out: {why}"))),
    };
    let key = encoder.model().weights;
    if !asked.held.iter().any(|held| held.snapshot.manifest().encoder == Some(key)) {
        return nothing(Some(OTHER.to_owned()));
    }
    let tokens: Result<Vec<Vec<u32>>, String> = texts.iter().map(|text| encoder.tokens(text, true)).collect();
    let queries = tokens.and_then(|ids| vectors(encoder.as_ref(), ids, true));
    let found = queries.and_then(|queries| {
        let queries: Vec<Arc<Vec<f32>>> = queries.into_iter().map(Arc::new).collect();
        scanned(asked, key, &queries).map_err(|failure| failure.to_string())
    });
    match found {
        Ok(found) => Meant { found, note: coverage(asked, key) },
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

fn scanned(asked: &Asked<'_>, key: ContentHash, queries: &[Arc<Vec<f32>>]) -> Result<Vec<Gathered>, Failure> {
    let deadline = asked.deadline;
    let mut places = Vec::new();
    let mut jobs: Vec<Job<Result<Nearest, Failure>>> = Vec::new();
    for (phrasing, query) in queries.iter().enumerate() {
        let fitting = asked.held.iter().enumerate().filter(|(_, held)| held.snapshot.manifest().encoder == Some(key));
        for (scope, held) in fitting {
            for (number, part) in held.snapshot.parts().iter().enumerate() {
                for vectors in &part.vectors {
                    let (collection, query) = (Arc::clone(&held.collection), Arc::clone(query));
                    let (vectors, dead) = (Arc::clone(vectors), Arc::clone(&part.dead));
                    places.push(Scanned { phrasing, scope: thin(scope), part: thin(number) });
                    jobs.push(Box::new(move || {
                        let mut late = || deadline.passed(collection.clock());
                        nearest(collection.io(deadline), &vectors, &query, (GATHER, &dead), &mut late)
                    }));
                }
            }
        }
    }
    let mut found: Vec<Gathered> = queries.iter().map(|_| Gathered::EMPTY).collect();
    for (place, answered) in places.into_iter().zip(asked.pool.urgent(deadline, jobs)) {
        let Some(gathered) = found.get_mut(place.phrasing) else { continue };
        match answered {
            Some(Ok(nearest)) => {
                gathered.whole &= nearest.whole;
                let (scope, part) = (place.scope, place.part);
                let rows = nearest.found.into_iter();
                gathered.candidates.extend(rows.map(|row| Candidate {
                    score: f64::from(row.score),
                    scope,
                    part,
                    row: row.row,
                }));
            }
            Some(Err(Failure::Late(_))) | None => gathered.whole = false,
            Some(Err(failure)) => return Err(failure),
        }
    }
    for gathered in &mut found {
        let candidates = &mut gathered.candidates;
        candidates.sort_by(|one, other| other.score.total_cmp(&one.score).then(one.place().cmp(&other.place())));
        candidates.truncate(GATHER);
    }
    Ok(found)
}
