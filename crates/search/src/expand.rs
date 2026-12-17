use std::cmp::Reverse;
use std::collections::BTreeMap;

use sift_core::fields::MARK;
use sift_core::query::Query;
use sift_core::words::apart;
use sift_index::lexicon::Lexicon;

use crate::gather::Asked;

pub(crate) const MOST_EXPANDED: usize = 64;
const REACH: usize = 48;
const NEAR: usize = 2;

#[derive(Default)]
pub(crate) struct Expanded {
    pub(crate) notes: Vec<String>,
    pub(crate) absent: Vec<(String, Option<String>)>,
}

pub(crate) fn expanded(asked: &Asked<'_>, query: &mut Query) -> Expanded {
    let lexicons = || asked.held.iter().flat_map(|held| held.snapshot.parts()).map(|part| &part.opened.lexicon);
    let mut expanded = Expanded::default();
    for prefix in &query.prefixes {
        let mut counts: BTreeMap<&str, u64> = BTreeMap::new();
        for (term, held) in lexicons().flat_map(|lexicon| lexicon.starting(prefix)) {
            *counts.entry(term).or_default() += u64::from(held);
        }
        let mut ranked: Vec<(&str, u64)> = counts.into_iter().collect();
        ranked.sort_by_key(|(term, held)| (Reverse(*held), *term));
        if ranked.is_empty() {
            expanded.absent.push((format!("{prefix}*"), None));
        }
        if ranked.len() > MOST_EXPANDED {
            let note =
                format!("`{prefix}*` matched {} words: the {MOST_EXPANDED} most common were searched", ranked.len());
            expanded.notes.push(note);
        }
        for (term, _) in ranked.into_iter().take(MOST_EXPANDED) {
            if !query.wanted.iter().any(|wanted| wanted == term) {
                query.wanted.push(term.to_owned());
            }
        }
    }
    for word in &query.said {
        if lexicons().all(|lexicon| lexicon.held(word) == 0) {
            expanded.absent.push((word.clone(), nearest(lexicons(), word)));
        }
    }
    expanded
}

fn nearest<'a>(lexicons: impl Iterator<Item = &'a Lexicon>, word: &str) -> Option<String> {
    let mut best: Option<(usize, Reverse<u32>, &str)> = None;
    for lexicon in lexicons {
        for (term, held) in lexicon.near(word, REACH).filter(|(term, _)| !term.starts_with(MARK)) {
            let distance = apart(word, term);
            let found = (distance, Reverse(held), term);
            if distance <= NEAR && best.is_none_or(|best| found < best) {
                best = Some(found);
            }
        }
    }
    best.map(|(_, _, term)| term.to_owned())
}
