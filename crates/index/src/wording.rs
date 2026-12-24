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
    pub fn of(mut terms: Vec<Weighted>) -> Self {
        terms.sort();
        terms.dedup_by(|later, earlier| later.text == earlier.text);
        let mut writer = Writer::default();
        for term in &terms {
            writer.byte(term.impact);
            writer.text(&term.text);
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
