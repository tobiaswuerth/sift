use sift_core::rows::RowSet;
use sift_index::best::{Found, Seeking, Wanted, best_read};
use sift_index::lex::Row;
use sift_index::words::{Survey, Surveyed, Words};
use sift_store::failure::Failure;
use sift_testkit::reference::exhaustive;
use sift_testkit::seeded::Seeded;

use crate::lexicon::row;
use crate::rig::{LEX_TAGS, Rig, Tested};
use crate::searching::{pairs, wanted};
use crate::sweeping::{WORDS, bounded};

const RANGE_ROWS: u32 = 128;
const IMPACTS: [u8; 3] = [1, 2, 255];
const RARITIES: [f64; 6] = [0.1, 0.2, 0.3, 0.7, 1.1, 1.3];

pub(crate) type Terms = &'static [(&'static str, u8)];

#[derive(Clone, Copy)]
pub(crate) struct Asked {
    pub(crate) term: &'static str,
    rarity: f64,
}

pub(crate) const fn asked(term: &'static str, rarity: f64) -> Asked {
    Asked { term, rarity }
}

const THREE: [Asked; 3] = [asked("alpha", 4.0), asked("beta", 2.0), asked("zeta", 1.0)];
const TWO: [Asked; 2] = [asked("alpha", 2.0), asked("beta", 1.0)];

pub(crate) struct Ranged {
    pub(crate) found: Vec<Found>,
    pub(crate) read: Surveyed,
}

fn written(rig: &Rig, path: &str, ranges: u32, held: &dyn Fn(u32, u32) -> Terms) -> Result<Words, Failure> {
    stored(rig, path, ranges, &|range, offset| held(range, offset).to_vec())
}

pub(crate) fn stored(
    rig: &Rig,
    path: &str,
    ranges: u32,
    held: &dyn Fn(u32, u32) -> Vec<(&'static str, u8)>,
) -> Result<Words, Failure> {
    let rows: Vec<Row> = (0..ranges.saturating_mul(RANGE_ROWS))
        .map(|number| row(0, 1, number, &held(number / RANGE_ROWS, number % RANGE_ROWS)))
        .collect();
    rig.lexed(path, rows)?;
    Ok(rig.opened(path)?.1)
}

pub(crate) fn rated(mut wanted: Vec<Wanted>, question: &[Asked]) -> Vec<Wanted> {
    wanted.iter_mut().zip(question).for_each(|(one, asked)| one.rarity = asked.rarity);
    wanted
}

pub(crate) fn ranged(
    rig: &Rig,
    words: &Words,
    question: &[Asked],
    barred: &RowSet,
    most: usize,
) -> Result<Ranged, Failure> {
    let io = rig.io();
    let survey = Survey::default();
    let wanted = rated(bounded(words, barred.rows(), io, &terms(question), &survey)?, question);
    let found = best_read(&Seeking { io, survey: &survey }, &wanted, barred, most)?;
    Ok(Ranged { found, read: survey.surveyed() })
}

pub(crate) fn plainly(
    rig: &Rig,
    words: &Words,
    question: &[Asked],
    barred: &RowSet,
    most: usize,
) -> Result<Vec<Found>, Failure> {
    let whole = rated(wanted(words, barred.rows(), rig.io(), &terms(question))?, question);
    Ok(exhaustive(&whole, barred, most))
}

pub(crate) fn terms(question: &[Asked]) -> Vec<&'static str> {
    question.iter().map(|asked| asked.term).collect()
}

fn drawn(seeded: &mut Seeded, range: u32) -> Vec<(&'static str, u8)> {
    let rich = range.is_multiple_of(9);
    let mut held = Vec::new();
    for (place, word) in (0_u64..).zip(WORDS) {
        let odds = if rich { 2 } else { place.saturating_add(2).saturating_mul(2) };
        if seeded.below(odds) == 0 {
            let chosen = usize::try_from(seeded.below(if rich { 3 } else { 2 })).unwrap_or(0);
            held.push((word, IMPACTS.get(chosen).copied().unwrap_or(1)));
        }
    }
    held
}

fn assert_equals_every_row(seed: u64, rows: u32) -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    let mut seeded = Seeded::new(seed);
    let lines: Vec<Row> = (0..rows).map(|number| row(0, 1, number, &drawn(&mut seeded, number / RANGE_ROWS))).collect();
    rig.lexed("drawn.lex", lines)?;
    let words = rig.opened("drawn.lex")?.1;
    let mut barred = RowSet::empty(rows);
    for _ in 0..seeded.below(u64::from(rows / 20).saturating_add(2)) {
        barred.insert(u32::try_from(seeded.below(u64::from(rows)))?);
    }
    let held: Vec<&str> = WORDS.into_iter().filter(|word| words.held(io, word).is_ok_and(|held| held > 0)).collect();
    for round in 0..6_usize {
        let from = usize::try_from(seeded.below(4))?;
        let terms: Vec<&str> = held.iter().copied().skip(from).step_by(round.rem_euclid(3).saturating_add(1)).collect();
        let survey = Survey::default();
        let mut ranged = bounded(&words, rows, io, &terms, &survey)?;
        let mut whole = wanted(&words, rows, io, &terms)?;
        if round >= 2 {
            let kinds = if round % 2 == 0 { 1 } else { 6 };
            for (one, other) in ranged.iter_mut().zip(&mut whole) {
                let chosen = usize::try_from(seeded.below(kinds))?;
                one.rarity = RARITIES.get(chosen).copied().unwrap_or(1.0);
                other.rarity = one.rarity;
            }
        }
        for most in [1, 10, 200] {
            let found = best_read(&Seeking { io, survey: &survey }, &ranged, &barred, most)?;
            let plain = exhaustive(&whole, &barred, most);
            assert_eq!(pairs(&found), pairs(&plain), "seed {seed} rows {rows} round {round} most {most}");
        }
    }
    Ok(())
}

#[test]
fn many_words_of_few_impacts_over_fewer_than_200_rows_equal_scoring_every_row() -> Tested {
    for (seed, rows) in [(1, 1), (2, 127), (3, 129), (4, 199)] {
        assert_equals_every_row(seed, rows)?;
    }
    Ok(())
}

#[test]
fn many_words_of_few_impacts_over_more_ranges_than_are_seeded_equal_scoring_every_row() -> Tested {
    assert_equals_every_row(11, 10_000)
}

#[test]
fn many_words_of_few_impacts_over_other_stores_of_many_ranges_equal_scoring_every_row() -> Tested {
    assert_equals_every_row(12, 9_500)
}

#[test]
fn a_row_that_ties_the_worst_kept_score_at_the_most_its_range_can_reach_is_kept() -> Tested {
    let rig = Rig::new();
    let words = written(&rig, "tie.lex", 65, &|range, offset| match (range, offset) {
        (0, 0) => &[("alpha", 5), ("beta", 10)],
        (1.., 0) => &[("alpha", 10)],
        (1.., 1) => &[("beta", 10)],
        _ => &[],
    })?;
    let barred = RowSet::empty(65 * RANGE_ROWS);
    let found = ranged(&rig, &words, &TWO, &barred, 1)?.found;
    assert_eq!(pairs(&found), [(0, 20.0_f64.to_bits())]);
    assert_eq!(pairs(&found), pairs(&plainly(&rig, &words, &TWO, &barred, 1)?));
    Ok(())
}

#[test]
fn a_ranges_first_bound_is_added_in_the_order_its_rows_are_added() -> Tested {
    let rig = Rig::new();
    let words = written(&rig, "order.lex", 65, &|range, offset| match (range, offset) {
        (_, 0) => &[("alpha", 1), ("beta", 1), ("gamma", 1)],
        (1.., 1) => &[("delta", 1)],
        _ => &[],
    })?;
    let question = [asked("alpha", 0.1), asked("beta", 0.3), asked("gamma", 1.1), asked("delta", 0.05)];
    let barred = RowSet::empty(65 * RANGE_ROWS);
    let found = ranged(&rig, &words, &question, &barred, 1)?.found;
    assert_eq!(pairs(&found), [(0, (1.1_f64 + 0.3 + 0.1).to_bits())]);
    assert_eq!(pairs(&found), pairs(&plainly(&rig, &words, &question, &barred, 1)?));
    Ok(())
}

#[test]
fn a_barred_row_that_holds_the_largest_sum_of_its_range_is_passed_over_for_the_next() -> Tested {
    let rig = Rig::new();
    let words = written(&rig, "barred.lex", 65, &|range, offset| match (range, offset) {
        (0, 0) => &[("alpha", 10), ("beta", 47)],
        (0, 1) => &[("alpha", 2), ("beta", 47)],
        (0, 2) => &[("alpha", 1)],
        (1.., 0) => &[("beta", 30)],
        (1.., 1) => &[("alpha", 25)],
        _ => &[],
    })?;
    let mut barred = RowSet::empty(65 * RANGE_ROWS);
    barred.insert(0);
    let found = ranged(&rig, &words, &TWO, &barred, 1)?.found;
    assert_eq!(pairs(&found), [(1, 51.0_f64.to_bits())]);
    assert_eq!(pairs(&found), pairs(&plainly(&rig, &words, &TWO, &barred, 1)?));
    Ok(())
}

const fn rare_and_common(range: u32, offset: u32) -> Terms {
    match (range, offset) {
        (..64, 0) => &[("alpha", 10), ("beta", 10), ("zeta", 10)],
        (..64, 1) => &[("beta", 30)],
        (64.., 0) => &[("alpha", 10)],
        _ => &[("beta", 10), ("zeta", 10)],
    }
}

#[test]
fn common_words_are_left_out_of_a_range_once_no_row_in_it_can_still_win() -> Tested {
    let rig = Rig::new();
    let words = written(&rig, "lock.lex", 200, &rare_and_common)?;
    let barred = RowSet::empty(200 * RANGE_ROWS);
    let answered = ranged(&rig, &words, &THREE, &barred, 10)?;
    assert_eq!(pairs(&answered.found), pairs(&plainly(&rig, &words, &THREE, &barred, 10)?));
    assert_eq!((answered.read.ranges, answered.read.scored), (200, 9_281));
    Ok(())
}

#[test]
fn a_word_left_out_of_some_ranges_is_added_again_from_later_stretches() -> Tested {
    let rig = Rig::new();
    let words = written(&rig, "again.lex", 300, &|range, offset| match (range, offset) {
        (64.., 0) if range % 8 == 7 => &[("alpha", 10), ("zeta", 40)],
        _ => rare_and_common(range, offset),
    })?;
    let barred = RowSet::empty(300 * RANGE_ROWS);
    let answered = ranged(&rig, &words, &THREE, &barred, 64)?;
    assert_eq!(pairs(&answered.found), pairs(&plainly(&rig, &words, &THREE, &barred, 64)?));
    assert_eq!(answered.found.first().map(|found| found.row), Some(71 * RANGE_ROWS));
    assert_eq!(answered.read.scored, 12_885);
    Ok(())
}

#[test]
fn a_damaged_head_of_a_word_left_out_of_its_range_is_not_noticed_there() -> Tested {
    let rig = Rig::new();
    written(&rig, "whole.lex", 200, &rare_and_common)?;
    let mut sections = rig.sections("whole.lex", &LEX_TAGS)?;
    for (tag, bytes) in &mut sections {
        if tag == "heads"
            && let Some(last) = bytes.last_mut()
        {
            *last = 20;
        }
    }
    rig.written("overstated.lex", &sections)?;
    let words = rig.opened("overstated.lex")?.1;
    let barred = RowSet::empty(200 * RANGE_ROWS);
    let alone = ranged(&rig, &words, &[asked("zeta", 1.0)], &barred, 30_000);
    assert_eq!(alone.err(), Some(Failure::Damaged("overstated.lex".into())));
    let among = ranged(&rig, &words, &THREE, &barred, 10);
    assert_eq!(among.map(|answered| answered.found.len()), Ok(10));
    Ok(())
}

const RARE_AND_COMMON: [Asked; 2] = [asked("alpha", 3.0), asked("zeta", 1.0)];

const fn one_row_ahead(_range: u32, offset: u32) -> Terms {
    if offset == 0 { &[("alpha", 10), ("zeta", 10)] } else { &[("zeta", 10)] }
}

#[test]
fn a_common_word_is_added_only_to_the_rows_that_can_still_enter_the_result() -> Tested {
    let rig = Rig::new();
    let words = written(&rig, "ahead.lex", 200, &one_row_ahead)?;
    let barred = RowSet::empty(200 * RANGE_ROWS);
    let answered = ranged(&rig, &words, &RARE_AND_COMMON, &barred, 10)?;
    let ahead: Vec<(u32, u64)> = (0..10).map(|range| (range * RANGE_ROWS, 40.0_f64.to_bits())).collect();
    assert_eq!(pairs(&answered.found), ahead);
    assert_eq!(answered.read.scored, 10 * 129 + 190 * 2);
    Ok(())
}

#[test]
fn a_row_that_ties_the_worst_kept_score_is_kept_though_what_is_left_to_add_was_rounded_down() -> Tested {
    let rig = Rig::new();
    let words = written(&rig, "rounded.lex", 65, &|range, offset| match (range, offset) {
        (_, 0) => &[("alpha", 1), ("beta", 1), ("gamma", 1)],
        (1.., 1) => &[("delta", 1), ("gamma", 1)],
        _ => &[("gamma", 1)],
    })?;
    let question = [asked("alpha", 0.4), asked("beta", 0.3), asked("gamma", 0.1), asked("delta", 0.05)];
    let barred = RowSet::empty(65 * RANGE_ROWS);
    let found = ranged(&rig, &words, &question, &barred, 1)?.found;
    assert_eq!(pairs(&found), [(0, (0.4_f64 + 0.3 + 0.1).to_bits())]);
    assert_eq!(pairs(&found), pairs(&plainly(&rig, &words, &question, &barred, 1)?));
    Ok(())
}

#[test]
fn a_word_found_above_the_most_its_range_states_is_damaged_though_only_open_rows_are_looked_up() -> Tested {
    let rig = Rig::new();
    written(&rig, "sound.lex", 200, &|range, offset| match (range, offset) {
        (199, 0) => &[("alpha", 11), ("zeta", 10)],
        _ => one_row_ahead(range, offset),
    })?;
    let mut sections = rig.sections("sound.lex", &LEX_TAGS)?;
    for (tag, bytes) in &mut sections {
        if tag == "heads"
            && let Some(last) = bytes.last_mut()
        {
            *last = 9;
        }
    }
    rig.written("understated.lex", &sections)?;
    let barred = RowSet::empty(200 * RANGE_ROWS);
    let sound = ranged(&rig, &rig.opened("sound.lex")?.1, &RARE_AND_COMMON, &barred, 10)?;
    assert_eq!(sound.found.first().map(|found| found.row), Some(199 * RANGE_ROWS));
    let understated = ranged(&rig, &rig.opened("understated.lex")?.1, &RARE_AND_COMMON, &barred, 10);
    assert_eq!(understated.err(), Some(Failure::Damaged("understated.lex".into())));
    Ok(())
}

const EVERY: u64 = 1_000;
const HELD: [(&str, u64); 8] = [
    ("alpha", 2),
    ("beta", 5),
    ("gamma", 15),
    ("delta", 100),
    ("epsilon", 300),
    ("eta", 600),
    ("theta", 950),
    ("zeta", EVERY),
];

fn skewed(seeded: &mut Seeded) -> Vec<(&'static str, u8)> {
    let mut held = Vec::new();
    for (word, share) in HELD {
        if seeded.below(EVERY) < share {
            held.push((word, u8::try_from(seeded.below(60)).unwrap_or(0).saturating_add(1)));
        }
    }
    held
}

#[test]
fn rare_words_among_common_ones_equal_scoring_every_row() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    let terms = HELD.map(|(word, _)| word);
    for (seed, rows) in [(21, 20_000), (22, 16_511)] {
        let mut seeded = Seeded::new(seed);
        let lines: Vec<Row> = (0..rows).map(|number| row(0, 1, number, &skewed(&mut seeded))).collect();
        let path = format!("{seed}.lex");
        rig.lexed(&path, lines)?;
        let words = rig.opened(&path)?.1;
        let mut barred = RowSet::empty(rows);
        (0..400).for_each(|_| barred.insert(u32::try_from(seeded.below(u64::from(rows))).unwrap_or(0)));
        for asked in [terms.get(..).unwrap_or_default(), terms.get(1..7).unwrap_or_default(), &["beta", "zeta"]] {
            let survey = Survey::default();
            let ranged = bounded(&words, rows, io, asked, &survey)?;
            let whole = wanted(&words, rows, io, asked)?;
            for most in [1, 10, 200] {
                let found = best_read(&Seeking { io, survey: &survey }, &ranged, &barred, most)?;
                let plain = exhaustive(&whole, &barred, most);
                assert_eq!(pairs(&found), pairs(&plain), "seed {seed}, {} words, most {most}", asked.len());
            }
        }
    }
    Ok(())
}
