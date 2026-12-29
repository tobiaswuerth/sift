use std::collections::BTreeSet;
use std::sync::Arc;

use sift_core::query::{MOST_TERMS, Query};

use crate::answer::{MOST_PHRASINGS, Missing, total};
use crate::asked::Asked;
use crate::expand::{Expanded, expand};
use crate::gather::{ByWords, Gathered, gathered};

const PHRASES_BEHIND: &str = ", and the phrases quoted behind them were not applied";

pub(crate) struct Prepared {
    pub(crate) queries: Vec<Arc<Query>>,
    pub(crate) absent: Vec<Missing>,
}

pub(crate) fn prepared(asked: &Asked<'_>, mut phrasings: Vec<Query>, notes: &mut Vec<String>) -> Prepared {
    if phrasings.iter().any(|query| query.cut) {
        let behind = if phrasings.iter().any(|query| query.phrases_behind > 0) { PHRASES_BEHIND } else { "" };
        notes.push(format!(
            "a phrasing of more than {MOST_TERMS} words was searched by words for its first {MOST_TERMS}{behind}; a \
             model, where set, read it whole"
        ));
    }
    if phrasings.iter().any(|query| query.quotes_cut) {
        notes.push(format!(
            "a phrasing quotes more than {MOST_TERMS} words: only its first {MOST_TERMS} quoted words were asked for as \
             phrases"
        ));
    }
    let mut told = Expanded::default();
    expand(asked, &mut phrasings, &mut told);
    notes.extend(told.notes);
    if asked.lacking {
        told.absent.clear();
    }
    Prepared { queries: phrasings.into_iter().map(Arc::new).collect(), absent: told.absent }
}

const fn empty(found: &Gathered) -> bool {
    !found.faulted && found.candidates.is_empty()
}

pub(crate) fn unquoted(asked: &Asked<'_>, queries: &[Arc<Query>], words: &ByWords, named: &[Missing]) -> Vec<Missing> {
    if asked.lacking {
        return Vec::new();
    }
    let words_named: BTreeSet<&str> = named.iter().map(|held| held.word.as_str()).collect();
    let is_named = |word: &String| words_named.contains(word.as_str());
    let in_vain = queries.iter().zip(&words.found).filter(|(_, found)| empty(found));
    let (mut met, mut nowhere) = (BTreeSet::new(), BTreeSet::new());
    let (mut phrases, mut unsure) = (Vec::new(), Vec::new());
    for (query, _) in in_vain {
        let required = query.required();
        let alone = asked.filter.is_none() && query.unwanted.is_empty() && required.len() == 1;
        for phrase in required.into_iter().flatten().filter(|phrase| !phrase.iter().any(is_named)) {
            if alone {
                nowhere.insert(phrase);
            }
            if met.insert(phrase) {
                phrases.push(phrase);
            }
        }
    }
    unsure.extend(phrases.iter().copied().filter(|phrase| !nowhere.contains(phrase)));
    for some in unsure.chunks(MOST_PHRASINGS) {
        let sought: Vec<Arc<Query>> = some.iter().map(|phrase| Arc::new(probe(phrase))).collect();
        let answered = gathered(asked, &sought, None, 1);
        let unfound = some.iter().zip(&answered.found).filter(|(_, found)| empty(found));
        nowhere.extend(unfound.map(|(phrase, _)| *phrase));
    }
    let unfound = phrases.into_iter().filter(|phrase| nowhere.contains(phrase));
    unfound.map(|phrase| Missing { word: format!("\"{}\"", phrase.join(" ")), nearest: None }).collect()
}

fn probe(phrase: &[String]) -> Query {
    let words: BTreeSet<String> = phrase.iter().cloned().collect();
    Query { wanted: words.into_iter().collect(), phrases: vec![phrase.to_vec()], ..Query::default() }
}

#[must_use]
pub fn fitted(absent: Vec<Missing>, room: usize, notes: &mut Vec<String>) -> Vec<Missing> {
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
