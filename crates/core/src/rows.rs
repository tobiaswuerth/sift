use std::ops::Range;

use crate::num::at;
use crate::wire::{Damaged, Reader, Writer};

pub struct Ranks {
    starts: Vec<u32>,
}

impl Ranks {
    #[must_use]
    pub fn of(set: &RowSet) -> Self {
        let mut starts = Vec::with_capacity(set.words.len().saturating_add(1));
        let mut before = 0_u32;
        for word in &set.words {
            starts.push(before);
            before = before.saturating_add(word.count_ones());
        }
        starts.push(before);
        Self { starts }
    }

    #[must_use]
    pub fn before(&self, set: &RowSet, row: u32) -> u32 {
        let place = at(row / 64).min(set.words.len());
        let word = set.words.get(place).copied().unwrap_or(0);
        let below = word & !(u64::MAX << (row % 64));
        self.starts.get(place).copied().unwrap_or(0).saturating_add(below.count_ones())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowSet {
    words: Vec<u64>,
    rows: u32,
}

impl RowSet {
    #[must_use]
    pub fn empty(rows: u32) -> Self {
        Self { words: vec![0; at(rows.div_ceil(64))], rows }
    }

    #[must_use]
    pub const fn rows(&self) -> u32 {
        self.rows
    }

    pub fn insert(&mut self, row: u32) {
        if row < self.rows
            && let Some(word) = self.words.get_mut(at(row / 64))
        {
            *word |= 1 << (row % 64);
        }
    }

    pub fn remove(&mut self, row: u32) {
        if let Some(word) = self.words.get_mut(at(row / 64)) {
            *word &= !(1 << (row % 64));
        }
    }

    #[must_use]
    pub fn contains(&self, row: u32) -> bool {
        self.words.get(at(row / 64)).is_some_and(|word| word & (1 << (row % 64)) != 0)
    }

    #[must_use]
    pub fn count(&self) -> u32 {
        self.words.iter().map(|word| word.count_ones()).sum()
    }

    #[must_use]
    pub fn below(&self, row: u32) -> u32 {
        let whole = at(row / 64).min(self.words.len());
        let full: u32 = self.words.iter().take(whole).map(|word| word.count_ones()).sum();
        let last = self.words.get(whole).map_or(0, |word| (word & !(u64::MAX << (row % 64))).count_ones());
        full.saturating_add(last)
    }

    pub fn join(&mut self, other: &Self) {
        for (word, more) in self.words.iter_mut().zip(&other.words) {
            *word |= more;
        }
    }

    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        writer.number(u64::from(self.rows));
        for word in &self.words {
            writer.long(*word);
        }
        writer.finish()
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Damaged> {
        let mut reader = Reader::new(bytes);
        let rows = reader.small()?;
        let mut words = Vec::new();
        for _ in 0..rows.div_ceil(64) {
            words.push(reader.long()?);
        }
        let spare = words.last().map_or(0, |last| last.checked_shr(rows % 64).unwrap_or(0));
        let whole = rows % 64 == 0 || spare == 0;
        if reader.is_empty() && whole { Ok(Self { words, rows }) } else { Err(Damaged) }
    }
}

fn raised(base: u32, bits: u64) -> impl Iterator<Item = u32> {
    let rest = |held: &u64| Some(held & held.wrapping_sub(1)).filter(|left| *left != 0);
    let each = std::iter::successors(Some(bits).filter(|held| *held != 0), rest);
    each.map(move |held| base.saturating_add(held.trailing_zeros()))
}

#[must_use]
pub fn overlapping(one: &RowSet, other: &RowSet) -> bool {
    one.words.iter().zip(&other.words).any(|(word, more)| word & more != 0)
}

#[must_use]
pub fn common(one: &RowSet, other: &RowSet) -> RowSet {
    let words = one.words.iter().zip(&other.words).map(|(word, more)| word & more);
    RowSet { words: words.collect(), rows: one.rows.min(other.rows) }
}

#[must_use]
pub fn complement(set: &RowSet) -> RowSet {
    let mut words: Vec<u64> = set.words.iter().map(|word| !word).collect();
    if let Some(last) = words.last_mut().filter(|_| !set.rows.is_multiple_of(64)) {
        *last &= !(u64::MAX << (set.rows % 64));
    }
    RowSet { words, rows: set.rows }
}

#[must_use]
pub fn counted(set: &RowSet, rows: Range<u32>) -> u32 {
    let first = rows.start / 64;
    let reached = (first..rows.end.div_ceil(64)).zip(set.words.get(at(first)..).unwrap_or_default());
    let within = reached.map(|(place, word)| {
        let base = place.saturating_mul(64);
        let after = word & (u64::MAX << rows.start.saturating_sub(base));
        let beyond = u64::MAX.checked_shl(rows.end.saturating_sub(base)).unwrap_or(0);
        (after & !beyond).count_ones()
    });
    within.sum()
}

#[must_use]
pub fn occupied(set: &RowSet, rows: Range<u32>) -> bool {
    if rows.is_empty() {
        return false;
    }
    let from = |row: u32| u64::MAX << (row % 64);
    let held = |place: usize| set.words.get(place).copied().unwrap_or(0);
    let (first, last) = (at(rows.start / 64), at(rows.end / 64).min(set.words.len()));
    if first == last {
        return held(first) & from(rows.start) & !from(rows.end) != 0;
    }
    let between = set.words.get(first.saturating_add(1)..last).unwrap_or_default();
    held(first) & from(rows.start) != 0 || between.iter().any(|word| *word != 0) || held(last) & !from(rows.end) != 0
}

pub fn absent(set: &RowSet) -> impl Iterator<Item = u32> + '_ {
    let words = (0_u32..).step_by(64).zip(&set.words);
    words.flat_map(|(base, word)| raised(base, !word)).take_while(|row| *row < set.rows)
}
