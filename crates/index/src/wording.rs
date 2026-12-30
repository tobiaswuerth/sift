use std::collections::BTreeSet;

use sift_core::num::{far, wide};
use sift_core::wire::{Damaged, Reader, Writer};
use sift_core::word_places::WordPlace;

pub(crate) const ONE_WORD: u32 = 1;
const FLAG_STATES: u64 = 2;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Weighted {
    pub text: String,
    pub impact: u8,
    pub places: BTreeSet<WordPlace>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rated<'a> {
    pub text: &'a str,
    pub impact: u8,
    pub places: WordPlaces<'a>,
}

#[derive(Default)]
pub(crate) struct Flagged {
    pub(crate) value: u64,
    pub(crate) flag: bool,
}

impl Flagged {
    pub(crate) fn write(&self, writer: &mut Writer) {
        writer.number(self.value.saturating_mul(FLAG_STATES).saturating_add(u64::from(self.flag)));
    }

    pub(crate) fn read(reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        let both = reader.number()?;
        Ok(Self { value: both / FLAG_STATES, flag: !both.is_multiple_of(FLAG_STATES) })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wording {
    packed: Box<[u8]>,
}

impl Wording {
    #[must_use]
    pub fn of(mut terms: Vec<Weighted>) -> Self {
        terms.sort();
        terms.dedup_by(|later, earlier| later.text == earlier.text);
        let mut writer = Writer::default();
        for term in &terms {
            let placed = !term.places.is_empty();
            writer.byte(term.impact);
            Flagged { value: wide(term.text.len()), flag: placed }.write(&mut writer);
            writer.raw(term.text.as_bytes());
            if placed {
                writer.bytes(&packed(&term.places));
            }
        }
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

fn packed(places: &BTreeSet<WordPlace>) -> Vec<u8> {
    let mut writer = Writer::default();
    let mut before = 0;
    for WordPlace { start, span } in places {
        let joined = *span != ONE_WORD;
        Flagged { value: u64::from(start.saturating_sub(before)), flag: joined }.write(&mut writer);
        if joined {
            writer.number(u64::from(*span));
        }
        before = *start;
    }
    writer.finish()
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
        let length = Flagged::read(&mut self.rest).unwrap_or_default();
        let text = str::from_utf8(self.rest.raw(far(length.value)).unwrap_or_default()).unwrap_or_default();
        let packed = if length.flag { self.rest.bytes().unwrap_or_default() } else { &[] };
        Some(Rated { text, impact, places: WordPlaces { packed, before: 0 } })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordPlaces<'a> {
    packed: &'a [u8],
    before: u32,
}

impl Iterator for WordPlaces<'_> {
    type Item = WordPlace;

    fn next(&mut self) -> Option<WordPlace> {
        if self.packed.is_empty() {
            return None;
        }
        let mut reader = Reader::new(self.packed);
        let apart = Flagged::read(&mut reader).unwrap_or_default();
        let start = self.before.saturating_add(u32::try_from(apart.value).unwrap_or(u32::MAX));
        let span = if apart.flag { reader.small().unwrap_or_default() } else { ONE_WORD };
        self.packed = reader.rest();
        self.before = start;
        Some(WordPlace { start, span })
    }
}
