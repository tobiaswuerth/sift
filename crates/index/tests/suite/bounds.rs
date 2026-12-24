use std::time::Duration;

use sift_core::rows::RowSet;
use sift_core::score::rarity;
use sift_core::time::Deadline;
use sift_index::best::{Seeking, Wanted, best_read};
use sift_index::lex::Row;
use sift_index::words::{InRange, Survey, Surveyed, Words};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::lexicon::row;
use crate::rig::{LEX_TAGS, Rig, Tested};
use crate::searching::best;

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
    let found = best(io, &wanted, &RowSet::empty(1280), 500, &mut || {
        asked += 1;
        asked > 1
    })?;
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
    let found = best(io, &wanted, &RowSet::empty(256), 1, &mut || false)?;
    assert_eq!(found.found.iter().map(|held| held.row).collect::<Vec<_>>(), [3]);
    assert!(found.whole);
    Ok(())
}

fn bounded(words: &Words, rows: u32, io: Io<'_>, terms: &[&str], survey: &Survey) -> Result<Vec<Wanted>, Failure> {
    let mut wanted = Vec::new();
    for term in terms {
        if let Some(list) = words.bounds(io, term, survey)? {
            wanted.push(Wanted { list, rarity: rarity(u64::from(rows), u64::from(words.held(io, term)?)) });
        }
    }
    Ok(wanted)
}

#[test]
fn a_word_list_is_read_by_the_ranges_that_can_enter_the_result() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    let rows: Vec<Row> =
        (0..1280_u32).map(|number| row(0, 1, number, &[("amber", if number / 128 == 7 { 200 } else { 10 })])).collect();
    rig.lexed("one.lex", rows)?;
    let (_, words) = rig.opened("one.lex")?;
    let survey = Survey::default();
    let wanted = bounded(&words, 1280, io, &["amber"], &survey)?;
    let found = best_read(&Seeking { io, survey: &survey }, &wanted, &RowSet::empty(1280), 3, &mut || false)?;
    assert_eq!(found.found.iter().map(|held| held.row).collect::<Vec<_>>(), [896, 897, 898]);
    assert_eq!(
        survey.surveyed(),
        Surveyed { postings: 128, scored: 128, bytes: 286, ranges: 10, pointers: 0, reads: 1 }
    );
    Ok(())
}

#[test]
fn bounds_are_kept_only_for_ranges_holding_a_wanted_word() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    let rows: Vec<Row> = (0..1280_u32)
        .map(|number| row(0, 1, number, &[(if number / 128 == 7 { "amber" } else { "other" }, 10)]))
        .collect();
    rig.lexed("one.lex", rows)?;
    let (_, words) = rig.opened("one.lex")?;
    let survey = Survey::default();
    let wanted = bounded(&words, 1280, io, &["amber"], &survey)?;
    let found = best_read(&Seeking { io, survey: &survey }, &wanted, &RowSet::empty(1280), 500, &mut || false)?;
    assert_eq!((found.found.len(), found.whole), (128, true));
    assert_eq!(
        survey.surveyed(),
        Surveyed { postings: 128, scored: 128, bytes: 259, ranges: 1, pointers: 0, reads: 1 }
    );
    Ok(())
}

#[test]
fn a_range_whose_most_impact_is_understated_is_damaged_when_read() -> Tested {
    let rig = Rig::new();
    rig.lexed("sound.lex", vec![row(0, 1, 0, &[("alpha", 9)])])?;
    let mut sections = rig.sections("sound.lex", &LEX_TAGS)?;
    for (tag, bytes) in &mut sections {
        if tag == "heads"
            && let Some(last) = bytes.last_mut()
        {
            *last = 1;
        }
    }
    rig.written("low.lex", &sections)?;
    let (_, words) = rig.opened("low.lex")?;
    let io = rig.io();
    let survey = Survey::default();
    let wanted = bounded(&words, 1, io, &["alpha"], &survey)?;
    let found = best_read(&Seeking { io, survey: &survey }, &wanted, &RowSet::empty(1), 10, &mut || false);
    assert_eq!(found.err(), Some(Failure::Damaged("low.lex".into())));
    Ok(())
}

#[test]
fn a_range_read_past_the_deadline_is_late_rather_than_damaged() -> Tested {
    let rig = Rig::new();
    rig.lexed("one.lex", vec![row(0, 1, 0, &[("alpha", 9)])])?;
    let (_, words) = rig.opened("one.lex")?;
    let io = rig.io();
    let survey = Survey::default();
    let wanted = bounded(&words, 1, io, &["alpha"], &survey)?;
    let deadline = Deadline::within(rig.clock.as_ref(), Duration::ZERO);
    let tight = Io { files: rig.files.as_ref(), cache: &rig.cache, deadline };
    let found = best_read(&Seeking { io: tight, survey: &survey }, &wanted, &RowSet::empty(1), 10, &mut || false)?;
    assert_eq!((found.found.len(), found.whole), (0, false));
    Ok(())
}

#[test]
fn a_loaded_list_hands_over_one_range_without_reading() -> Tested {
    let rig = Rig::new();
    rig.lexed("one.lex", vec![row(0, 1, 0, &[("alpha", 5)])])?;
    let io = rig.io();
    let (_, words) = rig.opened("one.lex")?;
    let list = words.list(io, "alpha")?.ok_or("list")?;
    let head = list.heads.first().ok_or("head")?;
    let survey = Survey::default();
    assert_eq!(list.range(io, head, &survey)?, [InRange { offset: 0, impact: 5 }]);
    assert_eq!(survey.surveyed(), Surveyed::default());
    Ok(())
}

#[test]
fn ranges_beyond_the_barred_rows_are_never_scored() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    let rows: Vec<Row> = (0..1280_u32)
        .map(|number| row(0, 1, number, &[(if number / 128 == 7 { "amber" } else { "other" }, 10)]))
        .collect();
    rig.lexed("one.lex", rows)?;
    let (_, words) = rig.opened("one.lex")?;
    let survey = Survey::default();
    let wanted = bounded(&words, 1280, io, &["amber"], &survey)?;
    let found = best_read(&Seeking { io, survey: &survey }, &wanted, &RowSet::empty(128), 500, &mut || false)?;
    assert_eq!((found.found.len(), found.whole), (0, true));
    assert_eq!(survey.surveyed(), Surveyed { postings: 0, scored: 0, bytes: 3, ranges: 0, pointers: 0, reads: 0 });
    Ok(())
}

#[test]
fn a_bounded_list_whose_heads_do_not_add_up_is_damaged() -> Tested {
    let rig = Rig::new();
    rig.lexed("sound.lex", vec![row(0, 1, 0, &[("alpha", 9)])])?;
    let mut sections = rig.sections("sound.lex", &LEX_TAGS)?;
    for (tag, bytes) in &mut sections {
        if tag == "heads"
            && let Some(length) = bytes.get_mut(1)
        {
            *length = 1;
        }
    }
    rig.written("long.lex", &sections)?;
    let (_, words) = rig.opened("long.lex")?;
    let survey = Survey::default();
    let read = words.bounds(rig.io(), "alpha", &survey);
    assert_eq!(read.err(), Some(Failure::Damaged("long.lex".into())));
    Ok(())
}

#[test]
fn a_range_just_past_the_barred_rows_is_not_scored() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    let rows: Vec<Row> =
        (0..256_u32).map(|number| row(0, 1, number, &[(if number < 128 { "other" } else { "amber" }, 10)])).collect();
    rig.lexed("one.lex", rows)?;
    let (_, words) = rig.opened("one.lex")?;
    let amber = wanted(&words, 256, io, &["amber"])?;
    assert_eq!(best(io, &amber, &RowSet::empty(256), 500, &mut || false)?.found.len(), 128);
    assert_eq!(best(io, &amber, &RowSet::empty(128), 500, &mut || false)?.found.len(), 0);
    Ok(())
}

#[test]
fn a_word_that_weighs_nothing_finds_no_row() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    rig.lexed("one.lex", vec![row(0, 1, 0, &[("alpha", 9)]), row(0, 2, 1, &[("alpha", 9)])])?;
    let (_, words) = rig.opened("one.lex")?;
    let list = words.list(io, "alpha")?.ok_or("the list")?;
    let weightless = [Wanted { list, rarity: 0.0 }];
    let found = best(io, &weightless, &RowSet::empty(2), 500, &mut || false)?;
    assert_eq!((found.found.len(), found.whole), (0, true));
    Ok(())
}
