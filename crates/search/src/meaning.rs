use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::held::Asker;
use sift_core::num::{at, thin};
use sift_core::query::Query;
use sift_core::rows::RowSet;
use sift_core::time::Moment;
use sift_encode::{Encoder, TextRole, Urgency, vectors};
use sift_index::scan::covered;
use sift_index::snapshot::Part;
use sift_index::vectors::shortened;

use crate::answer::Offer;
use crate::asked::{Asked, Pinned};
use crate::gather::{Barred, ByWords, Gathered, Site};
use crate::probing::{Shelf, swept};
use crate::unserved::{Note, Sayings, Unserved};

const UNMEANT: Sayings = Sayings {
    silent: "meaning was left out, as the model did not answer: the words were searched; search again, and look at `sift status` if this stays",
    crowded: "meaning was left out, as the model is full of other calls: the words were searched; search again",
    refused: "meaning was left out, as the model refused the question",
    not_now: "meaning was left out, as the model cannot run just now: the words were searched; search again later",
};
const UNENCODED: &str = "no passage is encoded yet: sync to encode them";
const JUST_ENCODED: &str = "the first passages were encoded while this was asked: search again";
const OTHER: &str = "the vectors come from another model than the one running";

pub(crate) struct Meant {
    pub(crate) found: Vec<Gathered>,
    pub(crate) note: Option<Note>,
    pub(crate) encoded: Moment,
    pub(crate) ran: bool,
}

pub(crate) fn meant(
    asked: &Asked<'_>,
    meaning: &Offer<dyn Encoder>,
    asked_for: &[Arc<Query>],
    words: &ByWords,
) -> Meant {
    let nothing = |note: Option<Note>| {
        let found = asked_for.iter().map(|_| Gathered::EMPTY).collect();
        Meant { found, note, encoded: asked.clock.now(), ran: false }
    };
    let any = asked.held.iter().flat_map(|held| held.snapshot.parts()).any(|part| !part.vectors.is_empty());
    let encoder = match meaning {
        Offer::Off => return nothing(None),
        Offer::Unencoded => {
            return nothing(Some(Note::LeftOut((if any { JUST_ENCODED } else { UNENCODED }).to_owned())));
        }
        Offer::Unready(why) => return nothing(Some(Note::LeftOut(why.clone()))),
        Offer::Ready(encoder) => encoder,
    };
    let key = encoder.told().package;
    if !any {
        return nothing(coverage(asked, key).map(Note::Said));
    }
    if !asked.held.iter().any(|held| held.snapshot.manifest().encoder == Some(key)) {
        return nothing(Some(Note::LeftOut(OTHER.to_owned())));
    }
    match encoded(encoder.as_ref(), asked_for, &asked.asker) {
        Ok(queries) => {
            let turned = asked.clock.now();
            let found = swept(asked, &shelved(asked, key, &queries, asked_for, &words.barred), &words.found);
            Meant { found, note: coverage(asked, key).map(Note::Said), encoded: turned, ran: true }
        }
        Err(unserved) => nothing(Some(unserved.told(&UNMEANT, asked.reasons))),
    }
}

fn encoded(encoder: &dyn Encoder, asked_for: &[Arc<Query>], asker: &Asker) -> Result<Vec<Arc<Vec<f32>>>, Unserved> {
    let mut tokens = Vec::with_capacity(asked_for.len());
    for query in asked_for {
        tokens.push(encoder.tokens(&query.plain, TextRole::Query)?);
    }
    let queries = vectors(encoder, tokens, Urgency::Search, asker)?;
    Ok(queries.into_iter().map(Arc::new).collect())
}

fn coverage(asked: &Asked<'_>, key: ContentHash) -> Option<String> {
    let mut rows = 0_u64;
    let mut held = 0_u64;
    for scope in &asked.held {
        let fits = scope.snapshot.manifest().encoder == Some(key);
        for part in scope.snapshot.parts() {
            rows = rows.saturating_add(u64::from(part.opened.rows.count().saturating_sub(part.dead.count())));
            let reached = if fits { covered(&part.vectors) } else { 0 };
            held = held.saturating_add(u64::from(reached.saturating_sub(part.dead.below(reached))));
        }
    }
    let percent = held.min(rows).saturating_mul(100).checked_div(rows).unwrap_or(0);
    (held < rows).then(|| format!("meaning covers {percent}% of passages"))
}

struct Phrasing<'a> {
    index: usize,
    query: &'a Arc<Vec<f32>>,
    quoted: &'a Arc<Query>,
    open: bool,
}

struct Shelving<'a, 'b> {
    asked: &'a Asked<'b>,
    key: ContentHash,
    barred: &'a Barred,
}

impl Shelving<'_, '_> {
    fn excluded(&self, which: &Phrasing<'_>, site: Site, part: &Part) -> Option<Arc<RowSet>> {
        match self.barred.get(&site) {
            Some(rows) => Some(Arc::clone(rows)),
            None if which.open => Some(Arc::clone(&part.dead)),
            None => None,
        }
    }

    fn phrasing(&self, which: &Phrasing<'_>, shelves: &mut Vec<Shelf>) {
        let fitting = self.asked.held.iter().enumerate();
        let fitting = fitting.filter(|(_, held)| held.snapshot.manifest().encoder == Some(self.key));
        let parts = fitting.flat_map(|(scope, held)| {
            let numbered = held.snapshot.parts().iter().enumerate();
            numbered.map(move |(number, part)| Housed { scope: thin(scope), number: thin(number), held, part })
        });
        for Housed { scope, number, held, part } in parts {
            let site = Site { phrasing: which.index, scope, part: number };
            let Some(excluded) = self.excluded(which, site, part) else { continue };
            shelves.extend(part.vectors.iter().map(|vectors| Shelf {
                site,
                collection: Arc::clone(&held.collection),
                part: part.clone(),
                vectors: Arc::clone(vectors),
                excluded: Arc::clone(&excluded),
                query: fitted(which.query, vectors.width()),
                quoted: Arc::clone(which.quoted),
            }));
        }
    }
}

fn fitted(query: &Arc<Vec<f32>>, width: u32) -> Arc<Vec<f32>> {
    if at(width) < query.len() { Arc::new(shortened(query, width)) } else { Arc::clone(query) }
}

struct Housed<'a> {
    scope: u32,
    number: u32,
    held: &'a Pinned,
    part: &'a Part,
}

fn shelved(
    asked: &Asked<'_>,
    key: ContentHash,
    queries: &[Arc<Vec<f32>>],
    asked_for: &[Arc<Query>],
    barred: &Barred,
) -> Vec<Shelf> {
    let shelving = Shelving { asked, key, barred };
    let mut shelves = Vec::new();
    for (index, (query, words)) in queries.iter().zip(asked_for).enumerate() {
        let open = asked.filter.is_none() && words.unwanted.is_empty() && words.required().is_empty();
        shelving.phrasing(&Phrasing { index, query, quoted: words, open }, &mut shelves);
    }
    shelves
}
