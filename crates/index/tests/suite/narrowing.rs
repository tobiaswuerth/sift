use sift_core::rows::RowSet;
use sift_index::words::Words;
use sift_store::failure::Failure;

use crate::leaving::{Asked, Ranged, asked, plainly, ranged, stored};
use crate::rig::{Rig, Tested};
use crate::searching::pairs;

const ALPHA_ZETA: [Asked; 2] = [asked("alpha", 4.0), asked("zeta", 1.0)];
const THREE_STEPS: [Asked; 3] = [asked("alpha", 4.0), asked("zeta", 1.0), asked("theta", 0.5)];

type Held = Vec<(&'static str, u8)>;

fn present<const WORDS: usize>(words: [Option<(&'static str, u8)>; WORDS]) -> Held {
    words.into_iter().flatten().collect()
}

fn assert_answer(rig: &Rig, words: &Words, question: &[Asked], most: usize) -> Result<Ranged, Failure> {
    let barred = RowSet::empty(2 * 128);
    let answered = ranged(rig, words, question, &barred, most)?;
    assert_eq!(pairs(&answered.found), pairs(&plainly(rig, words, question, &barred, most)?));
    Ok(answered)
}

fn probed(rig: &Rig, path: &str, rare: u32, entries: u32) -> Result<Words, Failure> {
    stored(rig, path, 2, &|range, offset| {
        present([
            (offset < if range == 0 { 1 } else { rare }).then_some(("alpha", 10)),
            (offset < if range == 0 { 1 } else { entries }).then_some(("zeta", 10)),
        ])
    })
}

#[test]
fn a_word_is_looked_up_for_at_most_an_eighth_of_its_entries_in_rows() -> Tested {
    for (rare, scored) in [(7, 16), (8, 18), (9, 2 + 9 + 64)] {
        let rig = Rig::new();
        let words = probed(&rig, "eighth.lex", rare, 64)?;
        let answered = assert_answer(&rig, &words, &ALPHA_ZETA, 1)?;
        assert_eq!(answered.read.scored, scored, "{rare} rows of 64 entries");
    }
    Ok(())
}

#[test]
fn a_word_is_looked_up_from_32_entries_in_a_range_on() -> Tested {
    for (entries, scored) in [(31, 2 + 1 + 31), (32, 4), (33, 4)] {
        let rig = Rig::new();
        let words = probed(&rig, "worth.lex", 1, entries)?;
        let answered = assert_answer(&rig, &words, &ALPHA_ZETA, 1)?;
        assert_eq!(answered.read.scored, scored, "{entries} entries");
    }
    Ok(())
}

#[test]
fn a_range_in_which_no_row_can_reach_the_threshold_is_left_unread() -> Tested {
    let rig = Rig::new();
    let words = stored(&rig, "none.lex", 2, &|range, offset| {
        present([
            (offset == 0).then_some(("alpha", 10)),
            (offset == range).then_some(("beta", 10)),
            (if range == 0 { offset == 0 } else { (2..42).contains(&offset) }).then_some(("zeta", 10)),
        ])
    })?;
    let question = [asked("alpha", 4.0), asked("beta", 4.0), asked("zeta", 1.0)];
    let answered = assert_answer(&rig, &words, &question, 1)?;
    assert_eq!((answered.read.postings, answered.read.scored), (5, 5));
    Ok(())
}

#[test]
fn a_range_is_left_once_the_last_listed_row_cannot_reach_the_threshold() -> Tested {
    let rig = Rig::new();
    let words = stored(&rig, "last.lex", 2, &|range, offset| {
        let common = if range == 0 { offset == 0 } else { (1..41).contains(&offset) };
        present([
            (offset == 0).then_some(("alpha", 10)),
            (common).then_some(("zeta", 10)),
            (common).then_some(("theta", 10)),
        ])
    })?;
    let answered = assert_answer(&rig, &words, &THREE_STEPS, 1)?;
    assert_eq!((answered.read.postings, answered.read.scored), (4 + 40, 5));
    Ok(())
}

#[test]
fn rows_that_a_looked_up_word_puts_out_of_reach_leave_the_list() -> Tested {
    let rig = Rig::new();
    let words = stored(&rig, "leaving.lex", 2, &|range, offset| {
        if range == 0 {
            present([
                (offset == 0).then_some(("alpha", 10)),
                (offset == 0).then_some(("zeta", 10)),
                (offset == 0).then_some(("theta", 10)),
                (offset == 1).then_some(("theta", 200)),
                (offset == 2).then_some(("theta", 120)),
            ])
        } else {
            let common = matches!(offset, 2 | 3 | 10..50);
            present([
                (offset < 4).then_some(("alpha", 10)),
                (common).then_some(("zeta", 20)),
                (common).then_some(("theta", 10)),
            ])
        }
    })?;
    let answered = assert_answer(&rig, &words, &THREE_STEPS, 3)?;
    assert_eq!(answered.found.iter().map(|found| found.row).collect::<Vec<_>>(), [1, 130, 131]);
    assert_eq!(answered.read.scored, 5 + 4 + 4 + 2);
    Ok(())
}

#[test]
fn rows_listed_once_stay_listed_after_a_word_that_was_added_for_every_entry() -> Tested {
    let rig = Rig::new();
    let words = stored(&rig, "once.lex", 2, &|range, offset| {
        let first = range == 0 && offset == 0;
        let rich = range == 1;
        present([
            (first || rich && offset < 10).then_some(("alpha", 10)),
            (first || rich).then_some(("gamma", 10)),
            (first || rich && (offset < 5 || (20..79).contains(&offset))).then_some(("beta", 10)),
            (first || rich && offset < 64).then_some(("zeta", 10)),
        ])
    })?;
    let question = [asked("alpha", 10.0), asked("gamma", 3.0), asked("beta", 2.0), asked("zeta", 1.0)];
    let answered = assert_answer(&rig, &words, &question, 1)?;
    assert_eq!(answered.read.scored, 4 + 10 + 10 + 64 + 64);
    Ok(())
}

#[test]
fn a_looked_up_row_that_ties_the_threshold_exactly_is_kept() -> Tested {
    let rig = Rig::new();
    let words = stored(&rig, "exact.lex", 2, &|range, offset| {
        let tied = if range == 0 { 5 } else { 1 };
        present([
            (offset == tied).then_some(("alpha", 10)),
            (offset == tied || range == 0 && (10..50).contains(&offset)).then_some(("zeta", 10)),
            (range == 1 && offset == 6).then_some(("zeta", 30)),
        ])
    })?;
    let unit = f64::from_bits(1);
    let question = [asked("alpha", 4.0 * unit), asked("zeta", unit)];
    let answered = assert_answer(&rig, &words, &question, 1)?;
    assert_eq!(pairs(&answered.found), [(5, 50)]);
    assert_eq!(answered.read.scored, 3 + 1 + 1);
    Ok(())
}

fn aimed(rig: &Rig, target: u32, holds: &dyn Fn(u32) -> bool) -> Result<Words, Failure> {
    stored(rig, "aimed.lex", 2, &|range, offset| {
        if range == 0 {
            present([
                (offset == 0).then_some(("alpha", 10)),
                (offset == 0).then_some(("zeta", 10)),
                (offset == 1).then_some(("zeta", 60)),
            ])
        } else {
            present([(offset == target).then_some(("alpha", 10)), (holds(offset)).then_some(("zeta", 20))])
        }
    })
}

fn assert_looked_up(target: u32, holds: &dyn Fn(u32) -> bool) -> Tested {
    let rig = Rig::new();
    let words = aimed(&rig, target, holds)?;
    let answered = assert_answer(&rig, &words, &ALPHA_ZETA, 2)?;
    let second = if holds(target) { 128_u32.saturating_add(target) } else { 1 };
    assert_eq!(answered.found.iter().map(|found| found.row).collect::<Vec<_>>().get(1), Some(&second.max(1)));
    assert_eq!(answered.read.scored, 3 + 1 + 1, "row {target}");
    Ok(())
}

#[test]
fn a_looked_up_word_is_found_at_the_first_and_the_last_row_of_a_full_range() -> Tested {
    for target in [0, 1, 64, 126, 127] {
        assert_looked_up(target, &|_| true)?;
    }
    Ok(())
}

#[test]
fn a_looked_up_word_is_found_where_every_absent_row_lies_on_one_side() -> Tested {
    assert_looked_up(100, &|offset| offset >= 88)?;
    assert_looked_up(127, &|offset| offset >= 88)?;
    assert_looked_up(5, &|offset| offset < 40)?;
    assert_looked_up(39, &|offset| offset < 40)
}

#[test]
fn a_looked_up_word_that_a_row_does_not_hold_adds_nothing_to_it() -> Tested {
    for target in [0, 5, 60, 127] {
        let rig = Rig::new();
        let words = aimed(&rig, target, &|offset| offset != target && offset.abs_diff(target) < 40)?;
        let answered = assert_answer(&rig, &words, &ALPHA_ZETA, 2)?;
        assert_eq!(answered.found.iter().map(|found| found.row).collect::<Vec<_>>(), [1, 0], "row {target}");
        assert_eq!(answered.read.scored, 3 + 1 + 1, "row {target}");
    }
    Ok(())
}

#[test]
fn a_word_with_one_entry_is_added_after_the_rows_are_listed() -> Tested {
    let rig = Rig::new();
    let words = stored(&rig, "one.lex", 2, &|range, offset| {
        let first = range == 0 && offset == 0;
        let rich = range == 1;
        present([
            (first || rich && offset == 7).then_some(("alpha", 10)),
            (first || rich && offset < 32).then_some(("gamma", 10)),
            (first || rich && offset < 8).then_some(("beta", 10)),
            (first || rich && offset == 7).then_some(("zeta", 10)),
        ])
    })?;
    let question = [asked("alpha", 10.0), asked("gamma", 3.0), asked("beta", 2.0), asked("zeta", 1.0)];
    let answered = assert_answer(&rig, &words, &question, 1)?;
    assert_eq!(answered.found.iter().map(|found| found.row).collect::<Vec<_>>(), [0]);
    assert_eq!(answered.read.scored, 4 + 1 + 1 + 1 + 1);
    Ok(())
}

#[test]
fn a_threshold_raised_in_one_window_of_32_ranges_closes_ranges_of_the_next() -> Tested {
    let rig = Rig::new();
    let words = stored(&rig, "windows.lex", 160, &|range, offset| {
        let common = match range {
            30 => 40,
            31 => 100,
            32 => 50,
            _ => 0,
        };
        present([
            (offset == 0 && (common > 0 || range >= 96)).then_some(("alpha", 255)),
            (offset == 0 && common > 0).then_some(("zeta", common)),
            (offset == 1 && range >= 96).then_some(("zeta", 255)),
        ])
    })?;
    let barred = RowSet::empty(160 * 128);
    let answered = ranged(&rig, &words, &ALPHA_ZETA, &barred, 1)?;
    assert_eq!(pairs(&answered.found), [(31 * 128, 1_120.0_f64.to_bits())]);
    assert_eq!(answered.read.scored, 64 * 2 + 2 * 2);
    Ok(())
}

#[test]
fn an_answer_of_no_rows_is_given_without_scoring_a_range() -> Tested {
    let rig = Rig::new();
    let words = probed(&rig, "nothing.lex", 1, 40)?;
    let barred = RowSet::empty(2 * 128);
    let answered = ranged(&rig, &words, &ALPHA_ZETA, &barred, 0)?;
    assert_eq!((answered.found.len(), answered.read.ranges, answered.read.scored), (0, 2, 0));
    Ok(())
}

#[test]
fn rows_too_many_to_look_up_are_listed_anew_before_the_next_word() -> Tested {
    let rig = Rig::new();
    let words = stored(&rig, "anew.lex", 2, &|range, offset| {
        let first = range == 0 && offset == 0;
        let rich = range == 1;
        present([
            (first || rich && offset < 20).then_some(("alpha", 10)),
            (first || rich && (offset < 2 || (30..92).contains(&offset))).then_some(("gamma", 10)),
            (first || rich && offset < 64).then_some(("zeta", 10)),
        ])
    })?;
    let question = [asked("alpha", 10.0), asked("gamma", 3.0), asked("zeta", 1.0)];
    let answered = assert_answer(&rig, &words, &question, 1)?;
    assert_eq!(answered.read.scored, 3 + 20 + 64 + 2);
    Ok(())
}
