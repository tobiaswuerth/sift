use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use sift_core::rows::{RowSet, common};
use sift_index::partial_list::PartialList;
use sift_store::failure::Failure;

use crate::phrases::{Alternatives, Quotes};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct RunEnd {
    row: u32,
    end: u32,
}

#[derive(Default)]
pub(crate) struct QuotedWords {
    lists: BTreeMap<String, PartialList>,
}

pub(crate) struct HeldTogether {
    pub(crate) words: QuotedWords,
    pub(crate) rows: RowSet,
}

impl HeldTogether {
    pub(crate) fn among(quotes: &Quotes<'_>, open: RowSet) -> Result<Self, Failure> {
        let mut words = QuotedWords::open(quotes, open.rows())?;
        let alone = quotes.query.phrases.iter().flatten().collect();
        let mut rows = words.holding_all(quotes, alone, open)?;
        for sides in &quotes.query.either {
            let mut held = RowSet::empty(rows.rows());
            for side in sides {
                held.join(&words.holding_all(quotes, side.iter().collect(), rows.clone())?);
            }
            rows = held;
        }
        Ok(Self { words, rows })
    }
}

impl QuotedWords {
    fn open(quotes: &Quotes<'_>, rows: u32) -> Result<Self, Failure> {
        let words: BTreeSet<&String> = quotes.query.required().into_iter().flatten().flatten().collect();
        let mut lists = BTreeMap::new();
        for word in words {
            let list = quotes.part.opened.words.bounds(quotes.io, word, quotes.survey)?;
            lists.extend(list.map(|list| (word.clone(), PartialList::unread(list, rows))));
        }
        Ok(Self { lists })
    }

    fn holding_all(
        &mut self,
        quotes: &Quotes<'_>,
        words: BTreeSet<&String>,
        mut open: RowSet,
    ) -> Result<RowSet, Failure> {
        let mut rarest_first: Vec<&String> = words.into_iter().collect();
        rarest_first.sort_by_key(|word| self.lists.get(*word).map_or(0, PartialList::held));
        for word in rarest_first {
            let Some(list) = self.lists.get_mut(word) else { return Ok(RowSet::empty(open.rows())) };
            list.read_among(quotes.io, &open, quotes.survey)?;
            open = common(&open, list.rows());
        }
        Ok(open)
    }

    pub(crate) fn standing(&self, quotes: &Quotes<'_>, mut rows: Vec<u32>) -> Result<Vec<u32>, Failure> {
        for sides in quotes.query.required() {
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
