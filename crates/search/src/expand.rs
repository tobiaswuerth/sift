use std::cmp::Reverse;
use std::collections::BTreeMap;

use sift_core::fields::MARK;
use sift_core::query::Query;
use sift_core::words::apart;
use sift_index::words::Words;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::answer::Missing;
use crate::gather::Asked;

pub(crate) const MOST_EXPANDED: usize = 64;
const NEAR_REACH: usize = 48;
const NEAR: usize = 2;

#[derive(Default)]
pub(crate) struct Expanded {
    pub(crate) notes: Vec<String>,
    pub(crate) absent: Vec<Missing>,
    pub(crate) found: bool,
}

struct Lexicon<'a> {
    io: Io<'a>,
    words: &'a Words,
}

fn lexicons<'a>(asked: &'a Asked<'_>) -> impl Iterator<Item = Lexicon<'a>> {
    asked.held.iter().flat_map(move |held| {
        let io = held.collection.io(asked.deadline);
        held.snapshot.parts().iter().map(move |part| Lexicon { io, words: &part.opened.words })
    })
}

pub(crate) fn expanded(asked: &Asked<'_>, query: &mut Query) -> Result<Expanded, Failure> {
    let mut expanded = Expanded::default();
    for prefix in query.prefixes.clone() {
        let ranked = common_first(asked, &prefix)?;
        if ranked.is_empty() {
            expanded.absent.push(Missing { word: format!("{prefix}*"), nearest: None });
        } else {
            expanded.found = true;
        }
        if ranked.len() > MOST_EXPANDED {
            let note =
                format!("`{prefix}*` matched {} words: the {MOST_EXPANDED} most common were searched", ranked.len());
            expanded.notes.push(note);
        }
        for term in ranked.into_iter().take(MOST_EXPANDED) {
            if !query.wanted.contains(&term) {
                query.wanted.push(term);
            }
        }
    }
    for word in &query.said {
        if held(asked, word)? {
            expanded.found = true;
        } else {
            expanded.absent.push(Missing { word: word.clone(), nearest: nearest(asked, word)? });
        }
    }
    Ok(expanded)
}

fn common_first(asked: &Asked<'_>, prefix: &str) -> Result<Vec<String>, Failure> {
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for lexicon in lexicons(asked) {
        let started = lexicon.words.starting(lexicon.io, prefix, &mut |term| {
            let count = counts.entry(term.text.clone()).or_default();
            *count = count.saturating_add(u64::from(term.held));
            true
        });
        started?;
    }
    let mut ranked: Vec<(String, u64)> = counts.into_iter().collect();
    ranked.sort_by(|one, other| other.1.cmp(&one.1).then_with(|| one.0.cmp(&other.0)));
    Ok(ranked.into_iter().map(|(term, _)| term).collect())
}

fn held(asked: &Asked<'_>, word: &str) -> Result<bool, Failure> {
    for lexicon in lexicons(asked) {
        if lexicon.words.held(lexicon.io, word)? > 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

fn nearest(asked: &Asked<'_>, word: &str) -> Result<Option<String>, Failure> {
    let mut best: Option<(usize, Reverse<u32>, String)> = None;
    for lexicon in lexicons(asked) {
        for term in
            lexicon.words.near(lexicon.io, word, NEAR_REACH)?.into_iter().filter(|term| !term.text.starts_with(MARK))
        {
            let distance = apart(word, &term.text);
            let found = (distance, Reverse(term.held), term.text);
            if distance <= NEAR && best.as_ref().is_none_or(|best| found < *best) {
                best = Some(found);
            }
        }
    }
    Ok(best.map(|(_, _, term)| term))
}
