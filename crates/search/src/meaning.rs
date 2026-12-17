use std::sync::Arc;

use sift_core::num::thin;
use sift_encode::{Encoder, vectors};
use sift_index::scan::{Nearest, covered, nearest};
use sift_sched::pool::Job;
use sift_store::failure::Failure;

use crate::gather::{Asked, Candidate, GATHER, Gathered};

pub(crate) struct Meant {
    pub(crate) found: Gathered,
    pub(crate) note: Option<String>,
}

pub(crate) fn meant(asked: &Asked<'_>, encoder: Option<&Arc<dyn Encoder>>, text: &str) -> Meant {
    let parts = asked.snapshot.parts();
    let rows: u64 = parts.iter().map(|part| u64::from(part.opened.lexicon.rows())).sum();
    let held: u64 = parts.iter().map(|part| u64::from(covered(&part.vectors))).sum();
    let nothing = |note: Option<String>| Meant { found: Gathered { candidates: Vec::new(), whole: true }, note };
    if held == 0 {
        return nothing(None);
    }
    let fits = |encoder: &&Arc<dyn Encoder>| asked.snapshot.manifest().encoder == Some(encoder.model().weights);
    let Some(encoder) = encoder.filter(fits) else {
        return nothing(Some("meaning was left out: the model of this store's vectors is not running".to_owned()));
    };
    let query = encoder.tokens(text, true).and_then(|ids| vectors(encoder.as_ref(), vec![ids], true));
    let found = query.and_then(|mut query| {
        scanned(asked, &Arc::new(query.pop().unwrap_or_default())).map_err(|failure| failure.to_string())
    });
    match found {
        Ok(found) => {
            let note = (held < rows).then(|| format!("meaning covers {}% of passages", held * 100 / rows.max(1)));
            Meant { found, note }
        }
        Err(reason) => nothing(Some(format!("meaning was left out: {reason}"))),
    }
}

fn scanned(asked: &Asked<'_>, query: &Arc<Vec<f32>>) -> Result<Gathered, Failure> {
    let deadline = asked.deadline;
    let mut jobs: Vec<Job<Result<(u32, Nearest), Failure>>> = Vec::new();
    for (number, part) in asked.snapshot.parts().iter().enumerate() {
        for vectors in &part.vectors {
            let (collection, query) = (Arc::clone(asked.collection), Arc::clone(query));
            let (vectors, dead) = (Arc::clone(vectors), Arc::clone(&part.dead));
            jobs.push(Box::new(move || {
                let mut late = || deadline.passed(collection.clock());
                let found = nearest(collection.io(deadline), &vectors, &query, (GATHER, &dead), &mut late)?;
                Ok((thin(number), found))
            }));
        }
    }
    let mut candidates = Vec::new();
    let mut whole = true;
    for answered in asked.pool.urgent(deadline, jobs) {
        match answered {
            Some(Ok((part, found))) => {
                whole &= found.whole;
                let near = found.found.into_iter();
                candidates.extend(near.map(|near| Candidate { score: f64::from(near.score), part, row: near.row }));
            }
            Some(Err(Failure::Late(_))) | None => whole = false,
            Some(Err(failure)) => return Err(failure),
        }
    }
    candidates.sort_by(|one, other| {
        other.score.total_cmp(&one.score).then(one.part.cmp(&other.part)).then(one.row.cmp(&other.row))
    });
    candidates.truncate(GATHER);
    Ok(Gathered { candidates, whole })
}
