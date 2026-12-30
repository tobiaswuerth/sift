use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use sift_index::words::List;
use sift_store::failure::Failure;

use crate::phrases::{Alternatives, Quotes};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct RunEnd {
    row: u32,
    end: u32,
}

pub(crate) struct QuotedWords {
    lists: BTreeMap<String, List>,
}

impl QuotedWords {
    pub(crate) fn open(quotes: &Quotes<'_>, required: &[Alternatives<'_>]) -> Result<Self, Failure> {
        let words: BTreeSet<&String> = required.iter().copied().flatten().flatten().collect();
        let mut lists = BTreeMap::new();
        for word in words {
            let list = quotes.part.opened.words.bounds(quotes.io, word, quotes.survey)?;
            lists.extend(list.map(|list| (word.clone(), list)));
        }
        Ok(Self { lists })
    }

    pub(crate) fn standing(
        &self,
        quotes: &Quotes<'_>,
        required: &[Alternatives<'_>],
        mut rows: Vec<u32>,
    ) -> Result<Vec<u32>, Failure> {
        for sides in required {
            rows = self.holding_either(quotes, sides, rows)?;
        }
        Ok(rows)
    }

    fn holding_either(
        &self,
        quotes: &Quotes<'_>,
        sides: Alternatives<'_>,
        mut rows: Vec<u32>,
    ) -> Result<Vec<u32>, Failure> {
        let mut standing = Vec::new();
        for side in sides {
            let held = self.holding(quotes, side, &rows)?;
            rows.retain(|row| held.binary_search(row).is_err());
            standing.extend(held);
        }
        Ok(standing)
    }

    fn holding(&self, quotes: &Quotes<'_>, phrase: &[String], rows: &[u32]) -> Result<Vec<u32>, Failure> {
        let mut before: Option<Vec<RunEnd>> = None;
        for word in phrase {
            before = Some(self.ends(quotes, word, rows, before.as_deref())?);
        }
        Ok(rows_of(&before.unwrap_or_default()))
    }

    fn ends(
        &self,
        quotes: &Quotes<'_>,
        word: &str,
        rows: &[u32],
        before: Option<&[RunEnd]>,
    ) -> Result<Vec<RunEnd>, Failure> {
        let Some(list) = self.lists.get(word) else { return Ok(Vec::new()) };
        let rows = before.map_or(Cow::Borrowed(rows), |ends| Cow::Owned(rows_of(ends)));
        let runs: Option<Vec<&[RunEnd]>> = before.map(|ends| in_rows(ends).collect());
        let follows = |nth: usize, start: u32| {
            let ended = |run: &&[RunEnd]| run.binary_search_by_key(&start, |one| one.end).is_ok();
            runs.as_ref().is_none_or(|runs| runs.get(nth).is_some_and(ended))
        };
        let places = list.places(quotes.io, &rows, quotes.survey)?;
        let mut ends = Vec::new();
        for (nth, row) in rows.iter().enumerate() {
            let next = places.of(nth).iter().filter(|place| follows(nth, place.start));
            ends.extend(next.map(|place| RunEnd { row: *row, end: place.start.saturating_add(place.span) }));
        }
        ends.sort_unstable();
        Ok(ends)
    }
}

fn in_rows(ends: &[RunEnd]) -> impl Iterator<Item = &[RunEnd]> {
    ends.chunk_by(|one, next| one.row == next.row)
}

fn rows_of(ends: &[RunEnd]) -> Vec<u32> {
    in_rows(ends).filter_map(|run| run.first()).map(|one| one.row).collect()
}
