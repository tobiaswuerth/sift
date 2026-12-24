use std::collections::BTreeSet;

use sift_core::query::holds;
use sift_core::rows::RowSet;
use sift_core::words::{level, sequence, unbroken};
use sift_index::best::Found;
use sift_index::snapshot::Part;
use sift_index::words::List;
use sift_store::failure::Failure;
use sift_store::files::Io;

pub(crate) fn barred_outside(
    io: Io<'_>,
    part: &Part,
    phrases: &[Vec<String>],
    barred: &mut RowSet,
    late: &mut dyn FnMut() -> bool,
) -> Result<Option<u32>, Failure> {
    let opened = &part.opened;
    let words: BTreeSet<&String> = phrases.iter().flatten().collect();
    let mut allowed: Option<Vec<u32>> = None;
    for word in words {
        if allowed.is_some() && late() {
            return Ok(None);
        }
        let rows: Vec<u32> = opened.words.list(io, word)?.iter().flat_map(List::rows).collect();
        allowed = Some(match allowed {
            None => rows.into_iter().filter(|row| !barred.contains(*row)).collect(),
            Some(before) => before.into_iter().filter(|row| rows.binary_search(row).is_ok()).collect(),
        });
    }
    let allowed = allowed.unwrap_or_default();
    let mut kept = allowed.iter().peekable();
    for row in 0..opened.rows.count() {
        if kept.next_if_eq(&&row).is_none() {
            barred.insert(row);
        }
    }
    Ok(Some(u32::try_from(allowed.len()).unwrap_or(u32::MAX)))
}

pub(crate) struct Quotes<'a> {
    pub(crate) io: Io<'a>,
    pub(crate) part: &'a Part,
    pub(crate) phrases: &'a [Vec<String>],
    pub(crate) most: usize,
}

pub(crate) struct Checked {
    pub(crate) found: Vec<Found>,
    pub(crate) whole: bool,
}

pub(crate) fn checked(
    quotes: &Quotes<'_>,
    found: Vec<Found>,
    late: &mut dyn FnMut() -> bool,
) -> Result<Checked, Failure> {
    let mut checked = Checked { found: Vec::new(), whole: true };
    for row in found {
        if checked.found.len() >= quotes.most {
            break;
        }
        if late() {
            checked.whole = false;
            break;
        }
        match held(quotes, row.row) {
            Ok(true) => checked.found.push(row),
            Ok(false) => {}
            Err(Failure::Late(_)) => {
                checked.whole = false;
                break;
            }
            Err(failure) => return Err(failure),
        }
    }
    Ok(checked)
}

fn all_held(spellings: &[Vec<String>], phrases: &[Vec<String>]) -> bool {
    phrases.iter().all(|phrase| spellings.iter().any(|words| holds(words, phrase)))
}

fn held(quotes: &Quotes<'_>, row: u32) -> Result<bool, Failure> {
    let Quotes { io, part, phrases, .. } = *quotes;
    let texts = &part.opened.texts;
    let Some(span) = part.opened.rows.span(io, row)? else { return Ok(false) };
    let text = texts.passage(io, span)?;
    let mut spellings = vec![sequence(&text)];
    if all_held(&spellings, phrases) {
        return Ok(true);
    }
    spellings.extend(unbroken(&text));
    spellings.extend(level(&text));
    if all_held(&spellings, phrases) {
        return Ok(true);
    }
    let above = texts.under(io, span.content, span.first_line)?.join(" ");
    spellings.push(sequence(&above));
    spellings.extend(level(&above));
    Ok(all_held(&spellings, phrases))
}
