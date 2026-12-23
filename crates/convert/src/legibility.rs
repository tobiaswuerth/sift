use std::ops::RangeInclusive;

use sift_core::num::thin;
use sift_proto::page::ReadingCause;

pub(crate) const LINE_END_HYPHEN: char = '\u{2}';
const HARDLY_ANY: u32 = 200;
const GARBLED_SHARE: u32 = 5;
const SAMPLED_PARTS: usize = 16;
const SAMPLED_RUN: usize = 8;
const PRIVATE_USE: RangeInclusive<char> = '\u{e000}'..='\u{f8ff}';

pub(crate) struct Doubt {
    pub(crate) garbled: bool,
    pub(crate) unseen: bool,
}

impl Doubt {
    pub(crate) const fn any(&self) -> bool {
        self.garbled || self.unseen
    }
}

pub(crate) struct PageLetter {
    pub(crate) garbled: bool,
    pub(crate) unseen: bool,
}

pub(crate) struct LetterCount {
    most: u32,
    all: u32,
    unseen: u32,
    garbled: u32,
}

impl LetterCount {
    pub(crate) fn among(letters: usize) -> Self {
        Self { most: thin(letters), all: 0, unseen: 0, garbled: 0 }
    }

    pub(crate) fn of(seen: &str) -> Self {
        let letters = seen.chars().filter(|sign| !sign.is_whitespace()).count();
        Self { all: thin(letters), ..Self::among(letters) }
    }

    pub(crate) fn add(&mut self, letter: &PageLetter) {
        self.all = self.all.saturating_add(1);
        self.unseen = self.unseen.saturating_add(u32::from(letter.unseen));
        self.garbled = self.garbled.saturating_add(u32::from(letter.garbled));
    }

    pub(crate) const fn surely_unseen(&self) -> bool {
        self.unseen > self.most.saturating_sub(self.unseen)
    }

    pub(crate) const fn are_hardly_any(&self) -> bool {
        self.all.saturating_sub(self.unseen) <= HARDLY_ANY
    }

    pub(crate) fn cause(&self) -> Option<ReadingCause> {
        if self.all == 0 {
            return Some(ReadingCause::Wordless);
        }
        if self.garbled.saturating_mul(GARBLED_SHARE) >= self.all {
            return Some(ReadingCause::Garbled);
        }
        (self.unseen > self.all.saturating_sub(self.unseen)).then_some(ReadingCause::Unseen)
    }
}

pub(crate) fn shown(text: &str) -> String {
    text.replace("\r\n", "\n").replace(LINE_END_HYPHEN, "-\n")
}

pub(crate) fn sampled<T>(letters: &[T]) -> impl Iterator<Item = &[T]> {
    letters.chunks(letters.len().div_ceil(SAMPLED_PARTS).max(1)).map(|part| part.get(..SAMPLED_RUN).unwrap_or(part))
}

pub(crate) fn no_writing(sign: char) -> bool {
    !sign.is_whitespace() && (sign.is_control() || sign == char::REPLACEMENT_CHARACTER || PRIVATE_USE.contains(&sign))
}
