use std::collections::BTreeSet;
use std::sync::Arc;

use sift_core::query::{MOST_TERMS, Query};

use crate::answer::{MOST_PHRASINGS, Missing, total};
use crate::asked::Asked;
use crate::expand::{Expanded, expand};
use crate::gather::{ByWords, Gathered, gathered};

pub(crate) struct Prepared {
    pub(crate) queries: Vec<Arc<Query>>,
    pub(crate) absent: Vec<Missing>,
    pub(crate) looked: bool,
}

pub(crate) fn prepared(asked: &Asked<'_>, mut phrasings: Vec<Query>, notes: &mut Vec<String>) -> Prepared {
    if phrasings.iter().any(|query| query.cut) {
        notes.push(format!(
            "a phrasing of more than {MOST_TERMS} words was searched by words for its first {MOST_TERMS}; a model, where \
             set, read it whole"
        ));
    }
    let mut told = Expanded::default();
    let looked = expand(asked, &mut phrasings, &mut told).is_ok();
    notes.extend(told.notes);
    Prepared { queries: phrasings.into_iter().map(Arc::new).collect(), absent: told.absent, looked }
}

const fn empty(found: &Gathered) -> bool {
    found.whole && !found.faulted && found.candidates.is_empty()
}

pub(crate) struct PhraseLook {
    pub(crate) absent: Vec<Missing>,
    pub(crate) looked: bool,
}

pub(crate) fn unquoted(asked: &Asked<'_>, queries: &[Arc<Query>], words: &ByWords, named: &[Missing]) -> PhraseLook {
    let is_named = |word: &String| named.iter().any(|held| held.word == *word);
    let in_vain = queries.iter().zip(&words.found).filter(|(_, found)| empty(found));
    let quoted = in_vain.flat_map(|(query, _)| &query.phrases).filter(|phrase| !phrase.iter().any(is_named));
    let mut met = BTreeSet::new();
    let phrases: Vec<&Vec<String>> = quoted.filter(|phrase| met.insert(*phrase)).collect();
    let mut unfound = PhraseLook { absent: Vec::new(), looked: true };
    for (number, some) in phrases.chunks(MOST_PHRASINGS).enumerate() {
        if number > 0 && asked.late() {
            unfound.looked = false;
            break;
        }
        let sought: Vec<Arc<Query>> = some.iter().map(|phrase| Arc::new(probe(phrase))).collect();
        let answered = gathered(asked, &sought, None);
        unfound.looked &= answered.found.iter().all(|found| found.whole);
        let nowhere = some.iter().zip(&answered.found).filter(|(_, found)| empty(found));
        let missing = nowhere.map(|(phrase, _)| Missing { word: format!("\"{}\"", phrase.join(" ")), nearest: None });
        unfound.absent.extend(missing);
    }
    unfound
}

fn probe(phrase: &[String]) -> Query {
    let words: BTreeSet<String> = phrase.iter().cloned().collect();
    Query { wanted: words.into_iter().collect(), phrases: vec![phrase.to_vec()], ..Query::default() }
}

pub(crate) fn fitted(absent: Vec<Missing>, room: usize, notes: &mut Vec<String>) -> Vec<Missing> {
    let mut left = room;
    let mut kept = Vec::new();
    let mut more = 0_usize;
    for missing in absent {
        let cost = total([missing.word.len(), missing.nearest.as_ref().map_or(0, String::len)]);
        if more == 0 && cost <= left {
            left = left.saturating_sub(cost);
            kept.push(missing);
        } else {
            more = more.saturating_add(1);
        }
    }
    if more > 0 {
        notes.push(format!("{more} more absent words are not named, for lack of size"));
    }
    kept
}
