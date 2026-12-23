use std::iter::Peekable;
use std::slice::Iter;

use sift_core::num::wide;
use sift_core::wire::{Reader, Writer};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Weighted {
    pub text: String,
    pub impact: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rated<'a> {
    pub text: &'a str,
    pub impact: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wording {
    packed: Box<[u8]>,
}

impl Wording {
    #[must_use]
    pub fn of(terms: Vec<Weighted>) -> Self {
        Self::default().with(terms)
    }

    #[must_use]
    pub fn with(&self, mut more: Vec<Weighted>) -> Self {
        more.sort();
        more.dedup_by(|later, earlier| later.text == earlier.text);
        let mut added = more.iter().peekable();
        let mut writer = Writer::default();
        for held in self.rated() {
            put_before(&mut writer, &mut added, held.text);
            put(&mut writer, held.text, held.impact);
        }
        added.for_each(|new| put(&mut writer, &new.text, new.impact));
        Self { packed: writer.finish().into_boxed_slice() }
    }

    #[must_use]
    pub fn rated(&self) -> Ratings<'_> {
        Ratings { rest: Reader::new(&self.packed) }
    }

    #[must_use]
    pub fn held(&self) -> u64 {
        wide(self.packed.len())
    }
}

fn put_before(writer: &mut Writer, added: &mut Peekable<Iter<'_, Weighted>>, held: &str) {
    while let Some(new) = added.next_if(|new| new.text.as_str() <= held) {
        if new.text != held {
            put(writer, &new.text, new.impact);
        }
    }
}

fn put(writer: &mut Writer, text: &str, impact: u8) {
    writer.byte(impact);
    writer.text(text);
}

pub struct Ratings<'a> {
    rest: Reader<'a>,
}

impl<'a> Iterator for Ratings<'a> {
    type Item = Rated<'a>;

    fn next(&mut self) -> Option<Rated<'a>> {
        if self.rest.is_empty() {
            return None;
        }
        let impact = self.rest.byte().unwrap_or_default();
        let text = self.rest.text().unwrap_or_default();
        Some(Rated { text, impact })
    }
}
