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
    let mut terms: Vec<(String, Vec<(u32, u8)>)> = lists.into_iter().collect();
    terms.sort_unstable_by(|one, other| one.0.cmp(&other.0));
    let mut writer = LexWriter::new(&places);
    for (term, list) in &terms {
        writer.term(term, list);
    }
    writer.finish()
}

/// Writes a word index term by term, the terms in sorted order and each list in row order.
pub struct LexWriter {
    table: Writer,
    dictionary: Writer,
    heads: Writer,
    hits: Writer,
    terms: u64,
}

impl LexWriter {
    #[must_use]
    pub fn new(places: &[(u32, u32, u32)]) -> Self {
        let mut table = Writer::default();
        table.number(wide(places.len()));
        for (content, first_line, last_line) in places {
            for value in [*content, *first_line, *last_line] {
                table.number(u64::from(value));
            }
        }
        let (dictionary, heads, hits) = (Writer::default(), Writer::default(), Writer::default());
        Self { table, dictionary, heads, hits, terms: 0 }
    }

    pub fn term(&mut self, term: &str, list: &[(u32, u8)]) {
        let before = (self.heads.written(), self.hits.written());
        listed(list, &mut self.heads, &mut self.hits);
        self.dictionary.text(term);
        self.dictionary.number(wide(list.len()));
        self.dictionary.number(self.heads.written() - before.0);
        self.dictionary.number(self.hits.written() - before.1);
        self.terms += 1;
    }

    #[must_use]
    pub fn finish(self) -> Vec<u8> {
        let mut dictionary = Writer::default();
        dictionary.number(self.terms);
        dictionary.raw(&self.dictionary.finish());
        packed(&[
            ("rows", &self.table.finish()),
            ("terms", &dictionary.finish()),
            ("heads", &self.heads.finish()),
            ("hits", &self.hits.finish()),
        ])
    }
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
