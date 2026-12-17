use std::collections::HashMap;

use sift_core::num::{thin, wide};
use sift_core::wire::Writer;
use sift_store::container::packed;

pub const RANGE: u32 = 128;

pub struct Row {
    pub content: u32,
    pub first_line: u32,
    pub last_line: u32,
    pub terms: Vec<(String, u8)>,
}

#[must_use]
pub fn lexed(rows: Vec<Row>) -> Vec<u8> {
    let mut lists: HashMap<String, Vec<(u32, u8)>> = HashMap::new();
    let mut places = Vec::with_capacity(rows.len());
    for (number, row) in rows.into_iter().enumerate() {
        places.push((row.content, row.first_line, row.last_line));
        for (term, impact) in row.terms {
            lists.entry(term).or_default().push((thin(number), impact));
        }
    }
    written(&places, lists.into_iter().collect())
}

/// The word index of rows given by their places and, for each term, its rows in order with their impacts.
#[must_use]
pub fn written(places: &[(u32, u32, u32)], mut terms: Vec<(String, Vec<(u32, u8)>)>) -> Vec<u8> {
    let mut table = Writer::default();
    table.number(wide(places.len()));
    for (content, first_line, last_line) in places {
        for value in [*content, *first_line, *last_line] {
            table.number(u64::from(value));
        }
    }
    terms.sort_unstable_by(|one, other| one.0.cmp(&other.0));
    let (mut dictionary, mut heads, mut hits) = (Writer::default(), Writer::default(), Writer::default());
    dictionary.number(wide(terms.len()));
    for (term, list) in &terms {
        let before = (heads.written(), hits.written());
        listed(list, &mut heads, &mut hits);
        dictionary.text(term);
        dictionary.number(wide(list.len()));
        dictionary.number(heads.written() - before.0);
        dictionary.number(hits.written() - before.1);
    }
    packed(&[
        ("rows", &table.finish()),
        ("terms", &dictionary.finish()),
        ("heads", &heads.finish()),
        ("hits", &hits.finish()),
    ])
}

fn listed(list: &[(u32, u8)], heads: &mut Writer, hits: &mut Writer) {
    let mut before = 0_u32;
    for group in list.chunk_by(|one, other| one.0 / RANGE == other.0 / RANGE) {
        let range = group.first().map_or(0, |(row, _)| row / RANGE);
        heads.number(u64::from(range - before));
        heads.byte(byte(group.len() - 1));
        heads.byte(group.iter().map(|(_, impact)| *impact).max().unwrap_or(0));
        for (row, impact) in group {
            hits.byte(byte(usize::try_from(row % RANGE).unwrap_or(0)));
            hits.byte(*impact);
        }
        before = range;
    }
}

fn byte(value: usize) -> u8 {
    u8::try_from(value).unwrap_or(u8::MAX)
}
