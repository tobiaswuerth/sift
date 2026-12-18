use std::cmp::Reverse;
use std::collections::BTreeMap;

use sift_core::fields::MARK;
use sift_core::query::Query;
use sift_core::words::apart;
use sift_index::words::Words;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::gather::Asked;

pub(crate) const MOST_EXPANDED: usize = 64;
const NEAR_REACH: usize = 48;
const NEAR: usize = 2;

#[derive(Default)]
pub(crate) struct Expanded {
    pub(crate) notes: Vec<String>,
    pub(crate) absent: Vec<(String, Option<String>)>,
}

fn words<'a>(asked: &'a Asked<'_>) -> impl Iterator<Item = (Io<'a>, &'a Words)> {
    asked.held.iter().flat_map(move |held| {
        let io = held.collection.io(asked.deadline);
        held.snapshot.parts().iter().map(move |part| (io, &part.opened.words))
    })
}

pub(crate) fn expanded(asked: &Asked<'_>, query: &mut Query) -> Result<Expanded, Failure> {
    let mut expanded = Expanded::default();
    for prefix in &query.prefixes {
        let mut counts: BTreeMap<String, u64> = BTreeMap::new();
        for (io, words) in words(asked) {
            words.starting(io, prefix, &mut |term| {
                *counts.entry(term.text.clone()).or_default() += u64::from(term.held);
                true
            })?;
        }
        let mut ranked: Vec<(String, u64)> = counts.into_iter().collect();
        ranked.sort_by(|one, other| other.1.cmp(&one.1).then_with(|| one.0.cmp(&other.0)));
        if ranked.is_empty() {
            expanded.absent.push((format!("{prefix}*"), None));
        }
        if ranked.len() > MOST_EXPANDED {
            let note =
                format!("`{prefix}*` matched {} words: the {MOST_EXPANDED} most common were searched", ranked.len());
            expanded.notes.push(note);
        }
        for (term, _) in ranked.into_iter().take(MOST_EXPANDED) {
            if !query.wanted.contains(&term) {
                query.wanted.push(term);
            }
        }
    }
    for word in &query.said {
        let mut held = false;
        for (io, words) in words(asked) {
            held = held || words.held(io, word)? > 0;
        }
        if !held {
            expanded.absent.push((word.clone(), nearest(asked, word)?));
        }
    }
    Ok(expanded)
}

fn nearest(asked: &Asked<'_>, word: &str) -> Result<Option<String>, Failure> {
    let mut best: Option<(usize, Reverse<u32>, String)> = None;
    for (io, words) in words(asked) {
        for term in words.near(io, word, NEAR_REACH)?.into_iter().filter(|term| !term.text.starts_with(MARK)) {
            let distance = apart(word, &term.text);
            let found = (distance, Reverse(term.held), term.text);
            if distance <= NEAR && best.as_ref().is_none_or(|best| found < *best) {
                best = Some(found);
            }
        }
    }
    Ok(best.map(|(_, _, term)| term))
}
