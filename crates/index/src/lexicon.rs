use std::ops::Range;
use std::path::Path;

use sift_core::num::{at, thin};
use sift_core::wire::{Damaged, Reader};
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::lex::RANGE;

/// Where a passage lies in its content: its lines, and the bytes of its first line before it (`from`) and of its last
/// line within it (`to`), as a passage may start or end inside a line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub content: u32,
    pub first_line: u32,
    pub last_line: u32,
    pub from: u32,
    pub to: u32,
}

struct Term {
    text: Box<str>,
    held: u32,
    heads: Range<u64>,
    hits: Range<u64>,
}

pub struct Head {
    pub range: u32,
    pub most: u8,
    hits: Range<usize>,
}

pub struct List {
    pub heads: Vec<Head>,
    hits: Vec<u8>,
}

impl List {
    pub fn hits(&self, head: &Head) -> impl Iterator<Item = (u8, u8)> + '_ {
        let bytes = self.hits.get(head.hits.clone()).unwrap_or_default();
        bytes.as_chunks::<2>().0.iter().map(|&[offset, impact]| (offset, impact))
    }

    pub fn rows(&self) -> impl Iterator<Item = u32> + '_ {
        self.pairs().map(|(row, _)| row)
    }

    pub fn pairs(&self) -> impl Iterator<Item = (u32, u8)> + '_ {
        self.heads.iter().flat_map(move |head| {
            let start = head.range.saturating_mul(RANGE);
            self.hits(head).map(move |(offset, impact)| (start + u32::from(offset), impact))
        })
    }
}

pub struct Lexicon {
    container: Container,
    places: Vec<Place>,
    terms: Vec<Term>,
}

impl Lexicon {
    pub fn open(io: Io<'_>, path: &Path) -> Result<Self, Failure> {
        let container = Container::open(io, path)?;
        let table = container.whole(io, "rows")?;
        let dictionary = container.whole(io, "terms")?;
        let places = places(&table).map_err(|_| container.damaged())?;
        let terms = terms(&dictionary).map_err(|_| container.damaged())?;
        Ok(Self { container, places, terms })
    }

    #[must_use]
    pub fn rows(&self) -> u32 {
        thin(self.places.len())
    }

    #[must_use]
    pub fn place(&self, row: u32) -> Option<Place> {
        self.places.get(at(row)).copied()
    }

    #[must_use]
    pub fn rows_of(&self, content: u32) -> Range<u32> {
        let start = self.places.partition_point(|place| place.content < content);
        let end = self.places.partition_point(|place| place.content <= content);
        thin(start)..thin(end)
    }

    #[must_use]
    pub fn held(&self, term: &str) -> u32 {
        self.term(term).map_or(0, |term| term.held)
    }

    pub fn list(&self, io: Io<'_>, term: &str) -> Result<Option<List>, Failure> {
        let Some(term) = self.term(term) else {
            return Ok(None);
        };
        let heads = self.container.read(io, "heads", term.heads.clone())?;
        let hits = self.container.read(io, "hits", term.hits.clone())?;
        decoded(&heads, hits).map(Some).map_err(|_| self.container.damaged())
    }

    pub fn starting<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = (&'a str, u32)> + 'a {
        let first = self.terms.partition_point(|term| term.text.as_ref() < prefix);
        let found = self.terms.get(first..).unwrap_or_default().iter();
        found.take_while(move |term| term.text.starts_with(prefix)).map(|term| (term.text.as_ref(), term.held))
    }

    pub fn near<'a>(&'a self, word: &str, reach: usize) -> impl Iterator<Item = (&'a str, u32)> + 'a {
        let place = self.terms.partition_point(|term| term.text.as_ref() < word);
        let around = self.terms.get(place.saturating_sub(reach)..(place + reach).min(self.terms.len()));
        around.unwrap_or_default().iter().map(|term| (term.text.as_ref(), term.held))
    }

    pub fn terms(&self) -> impl Iterator<Item = &str> {
        self.terms.iter().map(|term| term.text.as_ref())
    }

    fn term(&self, text: &str) -> Option<&Term> {
        let found = self.terms.binary_search_by(|term| term.text.as_ref().cmp(text)).ok()?;
        self.terms.get(found)
    }
}

fn places(table: &[u8]) -> Result<Vec<Place>, Damaged> {
    let mut reader = Reader::new(table);
    let mut places: Vec<Place> = Vec::new();
    for _ in 0..reader.number()? {
        let (content, first_line, last_line) = (reader.small()?, reader.small()?, reader.small()?);
        let place = Place { content, first_line, last_line, from: reader.small()?, to: reader.small()? };
        if places.last().is_some_and(|before| before.content > place.content) {
            return Err(Damaged);
        }
        places.push(place);
    }
    if reader.is_empty() { Ok(places) } else { Err(Damaged) }
}

fn terms(dictionary: &[u8]) -> Result<Vec<Term>, Damaged> {
    let mut reader = Reader::new(dictionary);
    let mut terms: Vec<Term> = Vec::new();
    let (mut heads, mut hits) = (0_u64, 0_u64);
    for _ in 0..reader.number()? {
        let text: Box<str> = reader.text()?.into();
        let held = reader.small()?;
        let heads_end = heads.checked_add(reader.number()?).ok_or(Damaged)?;
        let hits_end = hits.checked_add(reader.number()?).ok_or(Damaged)?;
        if terms.last().is_some_and(|before| before.text >= text) {
            return Err(Damaged);
        }
        terms.push(Term { text, held, heads: heads..heads_end, hits: hits..hits_end });
        (heads, hits) = (heads_end, hits_end);
    }
    if reader.is_empty() { Ok(terms) } else { Err(Damaged) }
}

fn decoded(heads: &[u8], hits: Vec<u8>) -> Result<List, Damaged> {
    let mut reader = Reader::new(heads);
    let mut list = List { heads: Vec::new(), hits };
    let (mut range, mut start) = (0_u32, 0_usize);
    while !reader.is_empty() {
        let step = reader.small()?;
        if step == 0 && !list.heads.is_empty() {
            return Err(Damaged);
        }
        range = range.checked_add(step).ok_or(Damaged)?;
        let end = start + 2 * (usize::from(reader.byte()?) + 1);
        list.heads.push(Head { range, most: reader.byte()?, hits: start..end });
        start = end;
    }
    if start == list.hits.len() { Ok(list) } else { Err(Damaged) }
}
