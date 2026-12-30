use std::collections::BTreeSet;

use sift_core::num::at;
use sift_core::query::{Query, holds};
use sift_core::rows::{RowSet, absent};
use sift_core::words::{level, sequence, unbroken};
use sift_index::best::Found;
use sift_index::rows::{RANGE, Span};
use sift_index::snapshot::Part;
use sift_index::texts::passages;
use sift_index::words::{List, Survey};
use sift_store::failure::Failure;
use sift_store::files::Io;

const READ_TOGETHER: usize = 128;

pub(crate) type Alternatives<'a> = &'a [Vec<String>];

pub(crate) struct Quotes<'a> {
    pub(crate) io: Io<'a>,
    pub(crate) part: &'a Part,
    pub(crate) query: &'a Query,
    pub(crate) survey: &'a Survey,
}

pub(crate) fn bar_rows_outside(quotes: &Quotes<'_>, barred: &mut RowSet) -> Result<(), Failure> {
    let words: BTreeSet<&String> = quotes.query.phrases.iter().flatten().collect();
    for word in words {
        bar_absent(barred, &listed(quotes, word)?);
    }
    for sides in &quotes.query.either {
        let mut open = RowSet::empty(barred.rows());
        for side in sides {
            open.join(&listed_together(quotes, side)?);
        }
        bar_absent(barred, &open);
    }
    Ok(())
}

fn bar_absent(barred: &mut RowSet, open: &RowSet) {
    absent(open).for_each(|row| barred.insert(row));
}

fn listed(quotes: &Quotes<'_>, word: &str) -> Result<RowSet, Failure> {
    let opened = &quotes.part.opened;
    let mut rows = RowSet::empty(opened.rows.count());
    opened.words.list(quotes.io, word)?.iter().flat_map(List::rows).for_each(|row| rows.insert(row));
    Ok(rows)
}

fn listed_together(quotes: &Quotes<'_>, side: &[String]) -> Result<RowSet, Failure> {
    let mut outside = RowSet::empty(quotes.part.opened.rows.count());
    for word in side {
        bar_absent(&mut outside, &listed(quotes, word)?);
    }
    Ok(complement(&outside))
}

pub(crate) fn complement(rows: &RowSet) -> RowSet {
    let mut others = RowSet::empty(rows.rows());
    bar_absent(&mut others, rows);
    others
}

pub(crate) fn checked(quotes: &Quotes<'_>, found: &[Found], most: usize) -> Result<Vec<Found>, Failure> {
    let (mut kept, mut rest) = (Vec::new(), found);
    while kept.len() < most && !rest.is_empty() {
        let owed = most.saturating_sub(kept.len()).min(READ_TOGETHER);
        let (next, later) = rest.split_at(owed.min(rest.len()));
        kept.extend(narrowed(next, |rows| holding(quotes, &rows))?);
        rest = later;
    }
    Ok(kept)
}

pub(crate) fn narrowed(
    found: &[Found],
    held: impl FnOnce(Vec<u32>) -> Result<Vec<u32>, Failure>,
) -> Result<Vec<Found>, Failure> {
    let mut rows: Vec<u32> = found.iter().map(|one| one.row).collect();
    rows.sort_unstable();
    let held: BTreeSet<u32> = held(rows)?.into_iter().collect();
    Ok(found.iter().filter(|one| held.contains(&one.row)).copied().collect())
}

struct SpannedRow {
    row: u32,
    span: Span,
}

fn holding(quotes: &Quotes<'_>, rows: &[u32]) -> Result<Vec<u32>, Failure> {
    let (texts, required) = (&quotes.part.opened.texts, quotes.query.required());
    let spanned = placed(quotes, rows)?;
    let spans: Vec<Span> = spanned.iter().map(|one| one.span).collect();
    let read = passages(texts, quotes.io, &spans)?;
    let open: Vec<Vec<Alternatives<'_>>> = read.iter().map(|text| owed_by(&required, text)).collect();
    let (whole, owing): (Vec<_>, Vec<_>) = spanned.iter().zip(&open).partition(|(_, owed)| owed.is_empty());
    let mut held: Vec<u32> = whole.into_iter().map(|(one, _)| one.row).collect();
    for alike in owing.chunk_by(|(one, _), (next, _)| one.span.content == next.span.content) {
        let content = alike.first().map_or(0, |(one, _)| one.span.content);
        let lines: Vec<u32> = alike.iter().map(|(one, _)| one.span.first_line).collect();
        let above = texts.unders(quotes.io, content, &lines)?;
        let under = alike.iter().zip(above).filter(|((_, owed), above)| owed_by(owed, &above.join(" ")).is_empty());
        held.extend(under.map(|((one, _), _)| one.row));
    }
    Ok(held)
}

fn placed(quotes: &Quotes<'_>, rows: &[u32]) -> Result<Vec<SpannedRow>, Failure> {
    let mut placed = Vec::with_capacity(rows.len());
    for near in rows.chunk_by(|one, next| one / RANGE == next / RANGE) {
        let Some((first, last)) = near.first().zip(near.last()) else { continue };
        let spans = quotes.part.opened.rows.spans(quotes.io, *first..last.saturating_add(1))?;
        let span = |row: u32| spans.get(at(row.saturating_sub(*first))).copied();
        placed.extend(near.iter().filter_map(|row| Some(SpannedRow { row: *row, span: span(*row)? })));
    }
    Ok(placed)
}

fn owed_by<'a>(required: &[Alternatives<'a>], text: &str) -> Vec<Alternatives<'a>> {
    let owed = unheld(required, &[sequence(text)]);
    if owed.is_empty() {
        return owed;
    }
    let respelled: Vec<Vec<String>> = unbroken(text).into_iter().chain(level(text)).collect();
    unheld(&owed, &respelled)
}

fn unheld<'a>(required: &[Alternatives<'a>], spellings: &[Vec<String>]) -> Vec<Alternatives<'a>> {
    let held = |phrase: &Vec<String>| spellings.iter().any(|words| holds(words, phrase));
    required.iter().copied().filter(|sides| !sides.iter().any(held)).collect()
}
