use std::collections::BTreeSet;

use sift_core::num::{at, far, wide};
use sift_proto::page::MOST_PAGES;

use crate::fault::ConvertFault;
use crate::pages::TOO_MANY_PAGES;

const MOST_NUMBERS: u64 = 64 << 20;
const TOO_MANY_NUMBERS: &str = "describes its pages with more than 67,108,864 numbers: save it anew";
const LITTLE_END: &[u8] = b"II";
const VERSION_FROM: u64 = 2;
const VERSION_OF_LARGE_FILES: u64 = 43;
const TAG_BYTES: usize = 2;
const COUNT_FROM: u64 = 4;

#[derive(Clone, Copy)]
struct TiffWidths {
    count: usize,
    entry: u32,
    word: usize,
}

const USUAL: TiffWidths = TiffWidths { count: 2, entry: 12, word: 4 };
const LARGE: TiffWidths = TiffWidths { count: 8, entry: 20, word: 8 };

struct Directories<'a> {
    bytes: &'a [u8],
    widths: TiffWidths,
}

impl<'a> Directories<'a> {
    fn of(bytes: &'a [u8]) -> Self {
        let usual = Self { bytes, widths: USUAL };
        let large = usual.number(VERSION_FROM, TAG_BYTES) == Some(VERSION_OF_LARGE_FILES);
        if large { Self { widths: LARGE, ..usual } } else { usual }
    }

    fn number(&self, from: u64, width: usize) -> Option<u64> {
        let held = self.bytes.get(far(from)..)?.get(..width)?;
        let joined = |sum: u64, byte: &u8| sum.unbounded_shl(u8::BITS) | u64::from(*byte);
        let little = self.bytes.starts_with(LITTLE_END);
        Some(if little { held.iter().rev().fold(0, joined) } else { held.iter().fold(0, joined) })
    }

    fn word(&self, from: u64) -> Option<u64> {
        self.number(from, self.widths.word)
    }

    fn numbers(&self, entry: u64) -> u64 {
        let read = self.number(entry, TAG_BYTES).is_some_and(|tag| matches!(tag, 254..=347 | 530));
        if read { self.word(entry.saturating_add(COUNT_FROM)).unwrap_or(0) } else { 0 }
    }
}

pub(crate) fn weigh(bytes: &[u8]) -> Result<(), ConvertFault> {
    let directories = Directories::of(bytes);
    let TiffWidths { count, entry, word } = directories.widths;
    let (mut seen, mut numbers) = (BTreeSet::new(), 0_u64);
    let mut next = directories.word(wide(word));
    while let Some(start) = next.filter(|start| *start > 0 && seen.insert(*start)) {
        if wide(seen.len()) > u64::from(MOST_PAGES) {
            return Err(ConvertFault::Refused(TOO_MANY_PAGES.to_owned()));
        }
        let entries = directories.number(start, count).unwrap_or(0);
        numbers = numbers.saturating_add(entries);
        let from = start.saturating_add(wide(count));
        let end = from.saturating_add(entries.saturating_mul(u64::from(entry)));
        if numbers <= MOST_NUMBERS {
            let named = (from..end).step_by(at(entry)).map(|place| directories.numbers(place));
            numbers = named.fold(numbers, u64::saturating_add);
        }
        if numbers > MOST_NUMBERS {
            return Err(ConvertFault::Refused(TOO_MANY_NUMBERS.to_owned()));
        }
        next = directories.word(end);
    }
    Ok(())
}
