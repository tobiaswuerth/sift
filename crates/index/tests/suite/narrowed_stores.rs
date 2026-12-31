use sift_core::rows::RowSet;
use sift_index::words::Words;
use sift_store::failure::Failure;
use sift_testkit::seeded::Seeded;

use crate::leaving::{Asked, asked, plainly, ranged, stored};
use crate::rig::{LEX_TAGS, Rig, Tested};
use crate::searching::pairs;

pub(crate) type Counts = (&'static str, &'static [u32]);

pub(crate) const SPREAD: [Counts; 4] = [
    ("alpha", &[0, 0, 1, 2, 3, 4, 5, 8]),
    ("beta", &[0, 1, 3, 4, 5, 7, 8, 9, 16, 17]),
    ("gamma", &[0, 31, 32, 33, 64, 128]),
    ("zeta", &[8, 31, 32, 33, 64, 128]),
];

pub(crate) const WEIGHTS: [[f64; 4]; 4] =
    [[8.0, 4.0, 1.0, 0.5], [6.0, 5.0, 2.0, 1.0], [1.0, 1.0, 1.0, 1.0], [0.0, 4.0, 2.0, 1.0]];

struct Placed {
    count: u32,
    stride: u32,
    shift: u32,
}

impl Placed {
    const fn holds(&self, offset: u32) -> bool {
        offset.wrapping_mul(self.stride).wrapping_add(self.shift).rem_euclid(128) < self.count
    }
}

fn below(seeded: &mut Seeded, bound: u32) -> u32 {
    u32::try_from(seeded.below(u64::from(bound))).unwrap_or(0)
}

fn placed(seeded: &mut Seeded, counts: &[u32]) -> Placed {
    let chosen = usize::try_from(seeded.below(u64::try_from(counts.len()).unwrap_or(1))).unwrap_or(0);
    let count = counts.get(chosen).copied().unwrap_or(0);
    Placed { count, stride: below(seeded, 64).saturating_mul(2).saturating_add(1), shift: below(seeded, 128) }
}

fn empty(range: u32) -> bool {
    range.rem_euclid(7) == 3 || (96..128).contains(&range)
}

pub(crate) struct Drawn {
    pub(crate) rows: u32,
    pub(crate) words: Words,
    pub(crate) barred: RowSet,
}

pub(crate) fn drawn(rig: &Rig, seed: u64, ranges: u32, impacts: u32) -> Result<Drawn, Failure> {
    let mut seeded = Seeded::new(seed);
    let shapes: Vec<Vec<Placed>> =
        (0..ranges).map(|_| SPREAD.iter().map(|(_, counts)| placed(&mut seeded, counts)).collect()).collect();
    let mixed = seeded.draw();
    let held = |range: u32, offset: u32| {
        let shape = usize::try_from(range).ok().and_then(|range| shapes.get(range)).filter(|_| !empty(range));
        let words = SPREAD.iter().zip(shape.into_iter().flatten()).filter(|(_, placed)| placed.holds(offset));
        words
            .map(|((word, _), placed)| {
                let place = range.saturating_mul(128).saturating_add(offset);
                let mut own = Seeded::new(mixed ^ u64::from(placed.shift.saturating_mul(65_536).saturating_add(place)));
                (*word, u8::try_from(below(&mut own, impacts).saturating_add(1)).unwrap_or(1))
            })
            .collect()
    };
    let words = stored(rig, &format!("{seed}.lex"), ranges, &held)?;
    let rows = ranges.saturating_mul(128);
    let mut barred = RowSet::empty(rows);
    (0..rows / 16).for_each(|_| barred.insert(below(&mut seeded, rows)));
    if ranges > 2 {
        let whole = below(&mut seeded, ranges).saturating_mul(128);
        (whole..whole.saturating_add(128)).for_each(|row| barred.insert(row));
    }
    Ok(Drawn { rows, words, barred })
}

fn assert_drawn_equals_every_row(seed: u64, ranges: u32, impacts: u32) -> Tested {
    let rig = Rig::new();
    let drawn = drawn(&rig, seed, ranges, impacts)?;
    let open = RowSet::empty(drawn.rows);
    let written: Vec<&str> =
        SPREAD.iter().map(|(word, _)| *word).filter(|word| drawn.words.held(rig.io(), word) != Ok(0)).collect();
    for (round, weights) in WEIGHTS.iter().enumerate() {
        let question: Vec<Asked> = SPREAD
            .iter()
            .zip(weights)
            .filter(|((word, _), _)| written.contains(word))
            .map(|((word, _), weight)| asked(word, *weight))
            .collect();
        for (most, barred) in [(1, &drawn.barred), (10, &drawn.barred), (200, &drawn.barred), (10, &open)] {
            let found = ranged(&rig, &drawn.words, &question, barred, most)?.found;
            let plain = plainly(&rig, &drawn.words, &question, barred, most)?;
            assert_eq!(pairs(&found), pairs(&plain), "seed {seed} ranges {ranges} round {round} most {most}");
        }
    }
    let alone = [asked("beta", 2.0)];
    for most in [1, 10, 200] {
        let found = ranged(&rig, &drawn.words, &alone, &drawn.barred, most)?.found;
        let plain = plainly(&rig, &drawn.words, &alone, &drawn.barred, most)?;
        assert_eq!(pairs(&found), pairs(&plain), "seed {seed} ranges {ranges} one word most {most}");
    }
    Ok(())
}

#[test]
fn rare_words_beside_full_ranges_in_stores_of_about_one_window_equal_scoring_every_row() -> Tested {
    for (seed, ranges) in [(41, 1), (42, 32), (43, 33)] {
        assert_drawn_equals_every_row(seed, ranges, 3)?;
    }
    Ok(())
}

#[test]
fn rare_words_beside_full_ranges_in_exactly_the_seeded_ranges_equal_scoring_every_row() -> Tested {
    assert_drawn_equals_every_row(44, 64, 60)
}

#[test]
fn rare_words_beside_full_ranges_over_several_windows_with_gaps_equal_scoring_every_row() -> Tested {
    assert_drawn_equals_every_row(45, 161, 3)
}

#[test]
fn rare_words_of_many_impacts_over_several_windows_with_gaps_equal_scoring_every_row() -> Tested {
    assert_drawn_equals_every_row(46, 161, 60)
}

#[test]
fn ranges_without_a_word_or_with_every_row_barred_are_not_counted() -> Tested {
    let rig = Rig::new();
    let words = stored(&rig, "counted.lex", 3, &|range, offset| {
        if range != 1 && offset == 0 { vec![("alpha", 9)] } else { Vec::new() }
    })?;
    let mut barred = RowSet::empty(3 * 128);
    (2 * 128..3 * 128).for_each(|row| barred.insert(row));
    let answered = ranged(&rig, &words, &[asked("alpha", 1.0)], &barred, 10)?;
    assert_eq!(pairs(&answered.found), [(0, 9.0_f64.to_bits())]);
    assert_eq!(answered.read.ranges, 1);
    Ok(())
}

#[test]
fn a_looked_up_impact_above_the_most_its_head_states_is_refused_as_damaged() -> Tested {
    let rig = Rig::new();
    stored(&rig, "sound.lex", 2, &|range, offset| match (range, offset) {
        (0, 0) => vec![("alpha", 10), ("zeta", 10)],
        (0, 1) => vec![("zeta", 60)],
        (_, 0) if range == 1 => vec![("alpha", 10), ("zeta", 20)],
        (_, 1..40) if range == 1 => vec![("zeta", 20)],
        _ => Vec::new(),
    })?;
    let mut sections = rig.sections("sound.lex", &LEX_TAGS)?;
    for (tag, bytes) in &mut sections {
        if tag == "heads"
            && let Some(last) = bytes.last_mut()
        {
            *last = 19;
        }
    }
    rig.written("above.lex", &sections)?;
    let question = [asked("alpha", 4.0), asked("zeta", 1.0)];
    let barred = RowSet::empty(2 * 128);
    let sound = ranged(&rig, &rig.opened("sound.lex")?.1, &question, &barred, 2)?;
    assert_eq!(sound.read.scored, 3 + 1 + 1);
    let above = ranged(&rig, &rig.opened("above.lex")?.1, &question, &barred, 2);
    assert_eq!(above.err(), Some(Failure::Damaged("above.lex".into())));
    Ok(())
}

#[test]
fn a_range_whose_entries_do_not_rise_is_refused_as_damaged_also_where_it_is_only_looked_up() -> Tested {
    let rig = Rig::new();
    stored(&rig, "sound.lex", 2, &|range, offset| match (range, offset) {
        (0, 0) => vec![("alpha", 10), ("zeta", 10)],
        (0, 1) => vec![("zeta", 60)],
        (_, 0) if range == 1 => vec![("alpha", 10), ("zeta", 20)],
        (_, 1..40) if range == 1 => vec![("zeta", 20)],
        _ => Vec::new(),
    })?;
    let question = [asked("alpha", 4.0), asked("zeta", 1.0)];
    let barred = RowSet::empty(2 * 128);
    let first_of_the_looked_up_range = 8;
    for (case, spots) in [("swapped", vec![(5, 30), (30, 5)]), ("moved", vec![(5, 100)]), ("twice", vec![(6, 5)])] {
        let mut sections = rig.sections("sound.lex", &LEX_TAGS)?;
        let hits = sections.iter_mut().find(|(tag, _)| tag == "hits").ok_or("the entries")?;
        for (entry, offset) in spots {
            *hits.1.get_mut(first_of_the_looked_up_range + 2 * entry).ok_or("an entry")? = offset;
        }
        let path = format!("{case}.lex");
        rig.written(&path, &sections)?;
        let ranked = ranged(&rig, &rig.opened(&path)?.1, &question, &barred, 2);
        assert_eq!(ranked.err(), Some(Failure::Damaged(path.into())), "{case}");
    }
    Ok(())
}
