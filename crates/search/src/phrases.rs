use sift_core::query::holds;
use sift_core::rows::RowSet;
use sift_core::time::Deadline;
use sift_core::words::sequence;
use sift_index::best::Found;
use sift_index::collection::Collection;
use sift_index::lexicon::List;
use sift_index::snapshot::Part;
use sift_store::failure::Failure;
use sift_store::files::Io;

pub(crate) const MOST_CHECKED: u32 = 20_000;

pub(crate) fn barred_outside(
    io: Io<'_>,
    part: &Part,
    phrases: &[Vec<String>],
    barred: &mut RowSet,
) -> Result<u32, Failure> {
    let lexicon = &part.opened.lexicon;
    let mut allowed: Option<Vec<u32>> = None;
    for word in phrases.iter().flatten() {
        let rows: Vec<u32> = lexicon.list(io, word)?.iter().flat_map(List::rows).collect();
        allowed = Some(match allowed {
            None => rows,
            Some(before) => before.into_iter().filter(|row| rows.binary_search(row).is_ok()).collect(),
        });
    }
    let allowed = allowed.unwrap_or_default();
    let mut kept = allowed.iter().peekable();
    for row in 0..lexicon.rows() {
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
    collection: &Collection,
    part: &Part,
    phrases: &[Vec<String>],
    found: Vec<Found>,
    (most, deadline): (usize, Deadline),
) -> Result<Checked, Failure> {
    let io = collection.io(deadline);
    let texts = &part.opened.texts;
    let mut checked = Checked { found: Vec::new(), whole: true };
    for row in found {
        if checked.found.len() >= most {
            break;
        }
        let Some(place) = part.opened.lexicon.place(row.row) else { continue };
        let lines = match texts.lines(io, place.content, place.first_line, place.last_line) {
            Err(Failure::Late(_)) => {
                checked.whole = false;
                break;
            }
            lines => lines?,
        };
        let words = sequence(&lines.join("\n"));
        // The heading path is read only for a phrase the passage itself does not hold.
        let headed = || sequence(&texts.under(place.content, place.first_line).join(" "));
        if phrases.iter().all(|phrase| holds(&words, phrase) || holds(&headed(), phrase)) {
            checked.found.push(row);
        }
    }
    Ok(checked)
}
