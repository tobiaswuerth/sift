use sift_core::rows::RowSet;
use sift_core::score::rarity;
use sift_index::best::{Wanted, best};
use sift_index::lex::Row;
use sift_index::words::Words;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::lexicon::row;
use crate::rig::{Rig, Tested};

fn wanted(words: &Words, rows: u32, io: Io<'_>, terms: &[&str]) -> Result<Vec<Wanted>, Failure> {
    let mut wanted = Vec::new();
    for term in terms {
        if let Some(list) = words.list(io, term)? {
            wanted.push(Wanted { list, rarity: rarity(u64::from(rows), u64::from(words.held(io, term)?)) });
        }
    }
    Ok(wanted)
}

#[test]
fn ranges_that_hold_none_of_the_words_are_never_looked_at() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    let rows: Vec<Row> = (0..1280_u32)
        .map(|number| row(0, 1, number, &[(if number / 128 == 7 { "amber" } else { "other" }, 10)]))
        .collect();
    rig.lexed("one.lex", rows)?;
    let (_, words) = rig.opened("one.lex")?;
    let wanted = wanted(&words, 1280, io, &["amber"])?;
    let mut asked = 0;
    let found = best(&wanted, &RowSet::empty(1280), 500, &mut || {
        asked += 1;
        asked > 1
    });
    assert_eq!((asked, found.whole, found.found.len()), (1, true, 128));
    Ok(())
}

#[test]
fn a_range_that_can_only_tie_the_worst_found_row_is_still_looked_at_for_a_lower_row() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    let rows: Vec<Row> = (0..256_u32)
        .map(|number| {
            let word = match number {
                3 | 200 => Some("alpha"),
                201..=203 => Some("beta"),
                _ => None,
            };
            let terms: Vec<(&str, u8)> = word.map(|word| (word, 100)).into_iter().collect();
            row(0, 1, number, &terms)
        })
        .collect();
    rig.lexed("one.lex", rows)?;
    let (_, words) = rig.opened("one.lex")?;
    let wanted = wanted(&words, 256, io, &["alpha", "beta"])?;
    let found = best(&wanted, &RowSet::empty(256), 1, &mut || false);
    assert_eq!(found.found.iter().map(|held| held.row).collect::<Vec<_>>(), [3]);
    assert!(found.whole);
    Ok(())
}
