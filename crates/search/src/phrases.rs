use sift_core::query::holds;
use sift_core::rows::RowSet;
use sift_core::words::sequence;
use sift_index::best::Found;
use sift_index::snapshot::Part;
use sift_index::words::List;
use sift_store::failure::Failure;
use sift_store::files::Io;

pub(crate) const MOST_CHECKED: u32 = 20_000;

pub(crate) fn barred_outside(
    io: Io<'_>,
    part: &Part,
    phrases: &[Vec<String>],
    barred: &mut RowSet,
) -> Result<u32, Failure> {
    let opened = &part.opened;
    let mut allowed: Option<Vec<u32>> = None;
    for word in phrases.iter().flatten() {
        let rows: Vec<u32> = opened.words.list(io, word)?.iter().flat_map(List::rows).collect();
        allowed = Some(match allowed {
            None => rows,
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
    Ok(u32::try_from(allowed.len()).unwrap_or(u32::MAX))
}

pub(crate) struct Checked {
    pub(crate) found: Vec<Found>,
    pub(crate) whole: bool,
}

pub(crate) fn checked(
    io: Io<'_>,
    part: &Part,
    phrases: &[Vec<String>],
    found: Vec<Found>,
    most: usize,
) -> Result<Checked, Failure> {
    let mut checked = Checked { found: Vec::new(), whole: true };
    for row in found {
        if checked.found.len() >= most {
            break;
        }
        match held(io, part, phrases, row.row) {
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

fn held(io: Io<'_>, part: &Part, phrases: &[Vec<String>], row: u32) -> Result<bool, Failure> {
    let texts = &part.opened.texts;
    let Some(place) = part.opened.rows.place(io, row)? else { return Ok(false) };
    let words = sequence(&texts.passage(io, place)?.join("\n"));
    if phrases.iter().all(|phrase| holds(&words, phrase)) {
        return Ok(true);
    }
    let headed = sequence(&texts.under(io, place.content, place.first_line)?.join(" "));
    Ok(phrases.iter().all(|phrase| holds(&words, phrase) || holds(&headed, phrase)))
}
