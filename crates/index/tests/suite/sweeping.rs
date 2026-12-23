use std::collections::BTreeMap;

use sift_core::rows::RowSet;
use sift_core::score::{rarity, weighed};
use sift_index::best::{Found, Seeking, Wanted, best_read};
use sift_index::lex::Row;
use sift_index::words::{Survey, Words};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_testkit::seeded::Seeded;

use crate::lexicon::row;
use crate::rig::{LEX_TAGS, Rig, Tested};

const WORDS: [&str; 30] = [
    "amber", "birch", "cedar", "dune", "ember", "fjord", "grove", "heath", "inlet", "jetty", "knoll", "ledge", "marsh",
    "notch", "oxbow", "plain", "quay", "ridge", "shoal", "tarn", "upland", "vale", "weir", "yew", "zenith", "atoll",
    "bluff", "crag", "delta", "esker",
];

fn held(seeded: &mut Seeded, common: u64) -> Vec<(&'static str, u8)> {
    let mut held = Vec::new();
    for (place, word) in (0_u64..).zip(WORDS) {
        let odds = common.saturating_mul(if place < 8 { 1 } else { place.saturating_add(2) });
        if seeded.below(odds) == 0 {
            held.push((word, u8::try_from(seeded.below(255)).unwrap_or(0).saturating_add(1)));
        }
    }
    held
}

struct Lexed {
    rows: Vec<Vec<(&'static str, u8)>>,
}

impl Lexed {
    fn drawn(seeded: &mut Seeded, count: u32, common: u64) -> Self {
        Self { rows: (0..count).map(|_| held(seeded, common)).collect() }
    }

    fn written(&self, rig: &Rig, path: &str) -> Result<Words, Failure> {
        let rows: Vec<Row> = (0_u32..).zip(&self.rows).map(|(number, terms)| row(0, 1, number, terms)).collect();
        rig.lexed(path, rows)?;
        Ok(rig.opened(path)?.1)
    }

    fn plainly(&self, wanted: &[Wanted], terms: &[&str], barred: &RowSet, most: usize) -> Vec<Scored> {
        let rarities: BTreeMap<&str, f64> = terms.iter().copied().zip(wanted.iter().map(|one| one.rarity)).collect();
        let score = |held: &[(&str, u8)]| {
            let found = held.iter().filter_map(|(word, impact)| Some(weighed(*rarities.get(word)?, *impact)));
            found.fold(None, |sum: Option<f64>, one| Some(sum.unwrap_or(0.0) + one))
        };
        let mut scored: Vec<Scored> = (0_u32..)
            .zip(&self.rows)
            .filter(|(number, _)| !barred.contains(*number))
            .filter_map(|(row, held)| Some(Scored { row, bits: score(held)?.to_bits() }))
            .collect();
        scored.sort_unstable_by(|left, right| right.bits.cmp(&left.bits).then(left.row.cmp(&right.row)));
        scored.truncate(most);
        scored
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Scored {
    row: u32,
    bits: u64,
}

fn scored(found: &[Found]) -> Vec<Scored> {
    found.iter().map(|one| Scored { row: one.row, bits: one.score.to_bits() }).collect()
}

fn bounded(words: &Words, rows: u32, io: Io<'_>, terms: &[&str], survey: &Survey) -> Result<Vec<Wanted>, Failure> {
    let mut wanted = Vec::new();
    for term in terms {
        let list = words.bounds(io, term, survey)?.ok_or_else(|| Failure::Damaged((*term).into()))?;
        wanted.push(Wanted { list, rarity: rarity(u64::from(rows), u64::from(words.held(io, term)?)) });
    }
    Ok(wanted)
}

#[test]
fn the_best_rows_of_many_words_are_those_a_plain_sum_over_every_row_finds() -> Tested {
    assert_plainly_best(0)
}

#[test]
fn the_best_rows_of_many_words_in_six_other_segments_are_those_a_plain_sum_finds() -> Tested {
    assert_plainly_best(1)
}

fn assert_plainly_best(first: usize) -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    for seed in (0..12_u64).skip(first).step_by(2) {
        let mut seeded = Seeded::new(seed.saturating_add(700));
        let count = 9_000_u32.saturating_add(u32::try_from(seeded.below(4_000))?);
        let lexed = Lexed::drawn(&mut seeded, count, 2_u64.saturating_add(seed % 5));
        let words = lexed.written(&rig, &format!("{seed}.lex"))?;
        let terms = WORDS.get(usize::try_from(seed % 7)?..).ok_or("words")?;
        let mut barred = RowSet::empty(count);
        (0..seed.saturating_mul(40))
            .for_each(|_| barred.insert(u32::try_from(seeded.below(u64::from(count))).unwrap_or(0)));
        for most in [1, 7, 200, 5_000] {
            let survey = Survey::default();
            let wanted = bounded(&words, count, io, terms, &survey)?;
            let best = best_read(&Seeking { io, survey: &survey }, &wanted, &barred, most, &mut || false)?;
            assert!(best.whole, "seed {seed} most {most}");
            assert_eq!(scored(&best.found), lexed.plainly(&wanted, terms, &barred, most), "seed {seed} most {most}");
        }
    }
    Ok(())
}

#[test]
fn a_question_of_thirty_words_reads_each_word_list_in_long_stretches() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    let mut seeded = Seeded::new(731);
    let lexed = Lexed::drawn(&mut seeded, 64_000, 3);
    let words = lexed.written(&rig, "long.lex")?;
    let survey = Survey::default();
    let wanted = bounded(&words, 64_000, io, &WORDS, &survey)?;
    let barred = RowSet::empty(64_000);
    let best = best_read(&Seeking { io, survey: &survey }, &wanted, &barred, 200, &mut || false)?;
    assert_eq!(scored(&best.found), lexed.plainly(&wanted, &WORDS, &barred, 200));
    let read = survey.surveyed();
    assert_eq!((read.ranges, read.reads), (500, 1_866));
    Ok(())
}

#[test]
fn a_range_read_within_a_stretch_whose_most_impact_is_understated_is_damaged() -> Tested {
    let rig = Rig::new();
    let rows: Vec<Row> = (0..128_u32 * 70)
        .map(|number| row(0, 1, number, &[("alpha", u8::try_from(200_u32.saturating_sub(number / 128)).unwrap_or(1))]))
        .collect();
    rig.lexed("sound.lex", rows)?;
    let mut sections = rig.sections("sound.lex", &LEX_TAGS)?;
    for (tag, bytes) in &mut sections {
        if tag == "heads"
            && let Some(last) = bytes.last_mut()
        {
            *last = 1;
        }
    }
    rig.written("low.lex", &sections)?;
    let io = rig.io();
    let survey = Survey::default();
    let count = 128 * 70;
    let sound = bounded(&rig.opened("sound.lex")?.1, count, io, &["alpha"], &survey)?;
    let whole = best_read(&Seeking { io, survey: &survey }, &sound, &RowSet::empty(count), 10_000, &mut || false)?;
    assert_eq!((whole.found.len(), whole.whole), (8_960, true));
    let low = bounded(&rig.opened("low.lex")?.1, count, io, &["alpha"], &survey)?;
    let found = best_read(&Seeking { io, survey: &survey }, &low, &RowSet::empty(count), 10_000, &mut || false);
    assert_eq!(found.err(), Some(Failure::Damaged("low.lex".into())));
    Ok(())
}

fn every_row(ranges: u32, impact: &dyn Fn(u32) -> u8) -> Vec<Row> {
    (0..ranges.saturating_mul(128)).map(|number| row(0, 1, number, &[("amber", impact(number / 128))])).collect()
}

fn reads_of(rig: &Rig, path: &str, ranges: u32) -> Result<u64, Failure> {
    let io = rig.io();
    let rows = ranges.saturating_mul(128);
    let survey = Survey::default();
    let wanted = bounded(&rig.opened(path)?.1, rows, io, &["amber"], &survey)?;
    let most = usize::try_from(rows).unwrap_or(usize::MAX);
    let best = best_read(&Seeking { io, survey: &survey }, &wanted, &RowSet::empty(rows), most, &mut || false)?;
    Ok(if best.found.len() == most && best.whole { survey.surveyed().reads } else { 0 })
}

#[test]
fn a_stretch_holds_up_to_64_kib_of_a_list_and_no_more() -> Tested {
    let rig = Rig::new();
    rig.lexed("even.lex", every_row(576, &|_| 9))?;
    assert_eq!(reads_of(&rig, "even.lex", 576)?, 66);
    Ok(())
}

#[test]
fn a_stretch_runs_over_up_to_4_kib_that_are_not_wanted_and_ends_before_more() -> Tested {
    let rig = Rig::new();
    let scored_first = |range: u32| matches!(range, 0..=30 | 40..=55 | 60..=76);
    rig.lexed("gaps.lex", every_row(80, &|range| if scored_first(range) { 200 } else { 9 }))?;
    assert_eq!(reads_of(&rig, "gaps.lex", 80)?, 66);
    Ok(())
}

#[test]
fn a_range_is_counted_once_though_its_first_word_weighs_nothing() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    rig.lexed("two.lex", vec![row(0, 1, 0, &[("alpha", 9), ("beta", 7)])])?;
    let words = rig.opened("two.lex")?.1;
    let survey = Survey::default();
    let mut wanted = bounded(&words, 1, io, &["alpha", "beta"], &survey)?;
    if let Some(first) = wanted.first_mut() {
        first.rarity = 0.0;
    }
    let best = best_read(&Seeking { io, survey: &survey }, &wanted, &RowSet::empty(1), 10, &mut || false)?;
    assert_eq!((best.found.len(), survey.surveyed().ranges), (1, 1));
    Ok(())
}

#[test]
fn a_search_that_runs_late_among_the_later_ranges_gives_what_it_found_and_says_so() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    rig.lexed("even.lex", every_row(70, &|_| 9))?;
    let survey = Survey::default();
    let wanted = bounded(&rig.opened("even.lex")?.1, 70 * 128, io, &["amber"], &survey)?;
    let mut asked = 0;
    let mut late = || {
        asked += 1;
        asked > 66
    };
    let best = best_read(&Seeking { io, survey: &survey }, &wanted, &RowSet::empty(70 * 128), 10_000, &mut late)?;
    assert_eq!((best.found.len(), best.whole), (66 * 128, false));
    Ok(())
}

#[test]
fn a_list_loaded_whole_is_scored_from_what_it_holds_without_a_read() -> Tested {
    let rig = Rig::new();
    let io = rig.io();
    rig.lexed("even.lex", every_row(70, &|range| u8::try_from(range).unwrap_or(0).saturating_add(1)))?;
    let words = rig.opened("even.lex")?.1;
    let list = words.list(io, "amber")?.ok_or("the list")?;
    let wanted = [Wanted { list, rarity: 1.0 }];
    let survey = Survey::default();
    let best = best_read(&Seeking { io, survey: &survey }, &wanted, &RowSet::empty(70 * 128), 10_000, &mut || false)?;
    let lowest = best.found.last().map(|found| (found.row, found.score.to_bits()));
    assert_eq!((best.found.len(), lowest, best.whole), (70 * 128, Some((127, 1.0_f64.to_bits())), true));
    assert_eq!(survey.surveyed().reads, 0);
    Ok(())
}
