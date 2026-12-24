use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::ops::Range;

use sift_core::words::{starts, terms, written};

struct Met {
    start: usize,
    words: BTreeSet<String>,
}

pub(crate) fn beginning(text: &str, passage: &Range<usize>, sought: &BTreeSet<&str>, room: usize) -> usize {
    let cut = text.get(passage.clone()).unwrap_or_default();
    let lead = room.div_euclid(2);
    let earliest = densest(&met(cut, sought), lead).saturating_sub(lead);
    let start = if earliest == 0 { 0 } else { starts(cut).into_iter().find(|start| *start >= earliest).unwrap_or(0) };
    passage.start.saturating_add(start)
}

fn met(text: &str, sought: &BTreeSet<&str>) -> Vec<Met> {
    let words = starts(text).into_iter().zip(written(text));
    let held = words.map(|(start, word)| Met {
        start,
        words: terms(word).into_iter().filter(|term| sought.contains(term.as_str())).collect(),
    });
    held.filter(|met| !met.words.is_empty()).collect()
}

fn densest(met: &[Met], reach: usize) -> usize {
    let near = |first: usize, start: usize| {
        let within = met.iter().skip(first).take_while(|other| other.start.saturating_sub(start) < reach);
        within.flat_map(|other| &other.words).collect::<BTreeSet<_>>().len()
    };
    let counted = met.iter().enumerate().map(|(first, each)| (near(first, each.start), Reverse(each.start)));
    counted.max().map_or(0, |(_, Reverse(start))| start)
}
