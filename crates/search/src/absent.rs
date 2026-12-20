use std::sync::Arc;

use sift_core::query::{MOST_TERMS, Query, parsed};
use sift_store::failure::Failure;

use crate::answer::{Missing, total};
use crate::expand::expanded;
use crate::gather::{Asked, ByWords, gathered};

pub(crate) struct Prepared {
    pub(crate) queries: Vec<Arc<Query>>,
    pub(crate) absent: Vec<Missing>,
    pub(crate) looked: bool,
}

pub(crate) fn prepared(asked: &Asked<'_>, phrasings: Vec<Query>, notes: &mut Vec<String>) -> Prepared {
    if phrasings.iter().any(|query| query.cut) {
        notes.push(format!(
            "a phrasing of more than {MOST_TERMS} words was searched by words for its first {MOST_TERMS}; a model, where \
             set, read it whole"
        ));
    }
    let mut prepared = Prepared { queries: Vec::new(), absent: Vec::new(), looked: true };
    for mut query in phrasings {
        match expanded(asked, &mut query) {
            Ok(found) => {
                notes.extend(found.notes);
                join(&mut prepared.absent, found.absent);
                if !found.found {
                    query.wanted.clear();
                }
            }
            Err(Failure::Late(_)) => prepared.looked = false,
            Err(failure) => {
                asked.wound(Some(&failure));
                notes.push(format!("words were looked up in part: {failure}"));
            }
        }
        prepared.queries.push(Arc::new(query));
    }
    prepared
}

pub(crate) fn unquoted(asked: &Asked<'_>, queries: &[Arc<Query>], words: &ByWords, named: &[Missing]) -> Vec<Missing> {
    let is_named = |word: &String| named.iter().any(|held| held.word == *word);
    let empty = queries
        .iter()
        .zip(&words.found)
        .filter(|(_, found)| found.whole && !found.faulted && found.candidates.is_empty());
    let mut absent = Vec::new();
    for (query, _) in empty {
        let phrases = query.phrases.iter().filter(|phrase| !phrase.iter().any(is_named));
        for quoted in phrases.map(|phrase| format!("\"{}\"", phrase.join(" "))) {
            if nowhere(asked, &quoted) {
                absent.push(Missing { word: quoted, nearest: None });
            }
        }
    }
    absent
}

fn nowhere(asked: &Asked<'_>, quoted: &str) -> bool {
    let held = parsed(quoted).map(|probe| gathered(asked, &[Arc::new(probe)]));
    held.is_ok_and(|held| {
        held.faults.is_empty()
            && held.found.iter().all(|found| found.whole && !found.faulted && found.candidates.is_empty())
    })
}

pub(crate) fn join(absent: &mut Vec<Missing>, more: Vec<Missing>) {
    for missing in more {
        if !absent.iter().any(|held| held.word == missing.word) {
            absent.push(missing);
        }
    }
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
