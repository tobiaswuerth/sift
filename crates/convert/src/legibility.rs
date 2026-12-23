use std::ops::RangeInclusive;

use sift_proto::page::ReadingCause;

const GARBLED_SHARE: u32 = 5;
const PRIVATE_USE: RangeInclusive<char> = '\u{e000}'..='\u{f8ff}';

pub(crate) struct PageLetter {
    pub(crate) sign: Option<char>,
    pub(crate) unseen: bool,
}

#[derive(Default)]
pub(crate) struct LetterCount {
    all: u32,
    unseen: u32,
    garbled: u32,
}

impl LetterCount {
    pub(crate) fn add(&mut self, letter: &PageLetter) {
        if letter.sign.is_some_and(char::is_whitespace) {
            return;
        }
        self.all = self.all.saturating_add(1);
        self.unseen = self.unseen.saturating_add(u32::from(letter.unseen));
        self.garbled = self.garbled.saturating_add(u32::from(letter.sign.is_none_or(no_writing)));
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

fn no_writing(sign: char) -> bool {
    sign.is_control() || sign == char::REPLACEMENT_CHARACTER || PRIVATE_USE.contains(&sign)
}
