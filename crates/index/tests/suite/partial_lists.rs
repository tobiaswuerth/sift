use std::collections::BTreeSet;
use std::path::PathBuf;

use sift_core::rows::RowSet;
use sift_core::word_places::WordPlace;
use sift_index::best::{Found, Seeking, Wanted, best_read};
use sift_index::partial_list::PartialList;
use sift_index::words::{Survey, Words};
use sift_store::failure::Failure;
use sift_testkit::seeded::Seeded;

use crate::rig::{Rig, Tested};
use crate::sweeping::bounded;
use crate::word_places::{RowsPlaced, TermsPlaced, drawn_places, evenly_placed, tabled, with_bytes};

const RANGE_ROWS: u32 = 128;

fn listed(rig: &Rig, words: &Words, rows: u32) -> Result<PartialList, Box<dyn std::error::Error>> {
    let list = words.bounds(rig.io(), "harbor", &Survey::default())?.ok_or("the list")?;
    Ok(PartialList::unread(list, rows))
}

fn open_at(rows: u32, open: &[u32]) -> RowSet {
    let mut set = RowSet::empty(rows);
    for row in open {
        set.insert(*row);
    }
    set
}

fn members(set: &RowSet) -> Vec<u32> {
    (0..set.rows()).filter(|row| set.contains(*row)).collect()
}

fn in_ranges(ranges: &[u32]) -> Vec<u32> {
    let rows = |range: &u32| {
        let first = range.saturating_mul(RANGE_ROWS);
        first..first.saturating_add(RANGE_ROWS)
    };
    ranges.iter().flat_map(rows).collect()
}

#[test]
fn a_list_read_twice_holds_the_rows_of_both_reads_and_reads_no_range_twice() -> Tested {
    let rig = Rig::new();
    rig.lexed("even.lex", tabled(1_000, &evenly_placed(1_000, 1)))?;
    let (_, words) = rig.opened("even.lex")?;
    let mut list = listed(&rig, &words, 1_000)?;
    let cases: [(&[u32], u64, &[u32]); 4] =
        [(&[3], 128, &[0]), (&[5, 200], 128, &[0, 1]), (&[7, 130], 0, &[0, 1]), (&[999], 104, &[0, 1, 7])];
    for (open, postings, ranges) in cases {
        let survey = Survey::default();
        list.read_among(rig.io(), &open_at(1_000, open), &survey)?;
        let held: Vec<u32> = in_ranges(ranges).into_iter().filter(|row| *row < 1_000).collect();
        assert_eq!((survey.surveyed().postings, members(list.rows())), (postings, held), "{open:?}");
    }
    assert_eq!(list.held(), 1_000);
    Ok(())
}

#[test]
fn ranges_that_lie_close_are_read_in_one_stretch_and_ranges_far_apart_each_in_their_own() -> Tested {
    let rig = Rig::new();
    let rows = 300 * RANGE_ROWS;
    rig.lexed("even.lex", tabled(rows, &evenly_placed(rows, 1)))?;
    let (_, words) = rig.opened("even.lex")?;
    let every: Vec<u32> = (0..300).collect();
    let cases: [(&[u32], u64, u64); 5] =
        [(&[0, 2], 1, 768), (&[0, 5], 1, 1_536), (&[0, 6], 2, 512), (&[1, 2, 20], 2, 768), (&every, 2, 76_800)];
    for (ranges, reads, bytes) in cases {
        let survey = Survey::default();
        let mut list = listed(&rig, &words, rows)?;
        let open: Vec<u32> = ranges.iter().map(|range| range * RANGE_ROWS).collect();
        list.read_among(rig.io(), &open_at(rows, &open), &survey)?;
        let surveyed = survey.surveyed();
        assert_eq!((surveyed.reads, surveyed.bytes), (reads, bytes), "{} ranges", ranges.len());
        assert_eq!(members(list.rows()), in_ranges(ranges), "{} ranges", ranges.len());
    }
    Ok(())
}

#[test]
fn a_list_read_in_part_answers_the_places_of_the_ranges_it_read_and_of_no_other_row() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(7_804);
    let table = 1_500_u32;
    let mut held = RowsPlaced::new();
    for row in (0..table).filter(|_| seeded.below(3) == 0).collect::<Vec<u32>>() {
        held.insert(row, drawn_places(&mut seeded));
    }
    rig.lexed("some.lex", tabled(table, &TermsPlaced::from([("harbor".to_owned(), held.clone())])))?;
    let (_, words) = rig.opened("some.lex")?;
    let mut answered = 0;
    for _ in 0..20 {
        let mut below = |bound: u32| u32::try_from(seeded.below(u64::from(bound))).unwrap_or(0);
        let open: Vec<u32> = (0..4).map(|_| below(table)).collect();
        let mut asked: Vec<u32> = (0..80).map(|_| below(table + 200)).collect();
        asked.extend(asked.clone().iter().rev().take(20));
        let read: BTreeSet<u32> = open.iter().map(|row| row / RANGE_ROWS).collect();
        let mut list = listed(&rig, &words, table)?;
        list.read_among(rig.io(), &open_at(table, &open), &Survey::default())?;
        let places = list.places(rig.io(), &asked, &Survey::default())?;
        let found: Vec<Vec<WordPlace>> = (0..asked.len()).map(|nth| places.of(nth).to_vec()).collect();
        let expected: Vec<Vec<WordPlace>> = asked
            .iter()
            .map(|row| held.get(row).filter(|_| read.contains(&(row / RANGE_ROWS))).cloned().unwrap_or_default())
            .collect();
        answered += expected.iter().filter(|stood| !stood.is_empty()).count();
        assert_eq!(found, expected, "open at {open:?}");
    }
    assert!(answered > 100, "{answered}");
    Ok(())
}

#[test]
fn a_damaged_range_of_a_list_is_refused_when_it_is_read_and_not_before() -> Tested {
    let rig = Rig::new();
    rig.lexed("even.lex", tabled(384, &evenly_placed(384, 1)))?;
    let hits = rig.sections("even.lex", &["hits"])?;
    assert_eq!(hits.first().and_then(|(_, held)| held.get(256..260)), Some(&[0, 7, 1, 7][..]));
    for (spot, bytes) in [(260, [1_u8]), (258, [3]), (257, [9])] {
        let path = with_bytes(&rig, "hits", spot, &bytes)?;
        let (_, words) = rig.opened(&path)?;
        let mut list = listed(&rig, &words, 384)?;
        list.read_among(rig.io(), &open_at(384, &[0, 300]), &Survey::default())?;
        assert_eq!(members(list.rows()), in_ranges(&[0, 2]), "{spot} {bytes:?}");
        let refused = list.read_among(rig.io(), &open_at(384, &[130]), &Survey::default());
        assert_eq!(refused, Err(Failure::Damaged(PathBuf::from(&path))), "{spot} {bytes:?}");
    }
    Ok(())
}

fn weighted_words(rows: u32, left_out: u32, seed: u64) -> Vec<sift_index::lex::Row> {
    let mut seeded = Seeded::new(seed);
    (0..rows)
        .map(|number| {
            let mut terms: Vec<(&str, u8)> = Vec::new();
            for (word, odds) in [("harbor", 2), ("quay", 5), ("weir", 40)] {
                let drawn = seeded.below(odds);
                let impact = u8::try_from(seeded.below(200)).unwrap_or(0).saturating_add(1);
                if drawn == 0 && number / RANGE_ROWS != left_out {
                    terms.push((word, impact));
                }
            }
            crate::lexicon::row(0, 1, number, &terms)
        })
        .collect()
}

fn rows_and_bits(found: &[Found]) -> Vec<(u32, u64)> {
    found.iter().map(|one| (one.row, one.score.to_bits())).collect()
}

#[test]
fn a_range_whose_rows_are_all_barred_ranks_as_if_it_had_no_entries_and_adds_none_of_them() -> Tested {
    let rig = Rig::new();
    let (rows, shut) = (2_000_u32, 3);
    rig.lexed("full.lex", weighted_words(rows, u32::MAX, 7_805))?;
    rig.lexed("cut.lex", weighted_words(rows, shut, 7_805))?;
    let terms = ["harbor", "quay", "weir"];
    let (_, full) = rig.opened("full.lex")?;
    let (_, cut) = rig.opened("cut.lex")?;
    let barred = open_at(rows, &in_ranges(&[shut]));
    for most in [1, 20, 5_000] {
        let (with, without) = (Survey::default(), Survey::default());
        let whole = bounded(&full, rows, rig.io(), &terms, &Survey::default())?;
        let rarities: Vec<f64> = whole.iter().map(|one| one.rarity).collect();
        let mut fewer: Vec<Wanted> = bounded(&cut, rows, rig.io(), &terms, &Survey::default())?;
        fewer.iter_mut().zip(rarities).for_each(|(one, rarity)| one.rarity = rarity);
        let barring = best_read(&Seeking { io: rig.io(), survey: &with }, &whole, &barred, most)?;
        let lacking = best_read(&Seeking { io: rig.io(), survey: &without }, &fewer, &RowSet::empty(rows), most)?;
        assert_eq!(rows_and_bits(&barring), rows_and_bits(&lacking), "{most}");
        let (with, without) = (with.surveyed(), without.surveyed());
        assert_eq!((with.scored, with.ranges), (without.scored, without.ranges), "{most}");
    }
    Ok(())
}

#[test]
fn a_segment_whose_rows_are_all_barred_gives_nothing_and_reads_nothing() -> Tested {
    let rig = Rig::new();
    let rows = 1_000_u32;
    rig.lexed("full.lex", weighted_words(rows, u32::MAX, 7_806))?;
    let (_, words) = rig.opened("full.lex")?;
    let wanted = bounded(&words, rows, rig.io(), &["harbor", "quay"], &Survey::default())?;
    let every: Vec<u32> = (0..rows).collect();
    let survey = Survey::default();
    let found = best_read(&Seeking { io: rig.io(), survey: &survey }, &wanted, &open_at(rows, &every), 10)?;
    let surveyed = survey.surveyed();
    assert_eq!((found.len(), surveyed.scored, surveyed.postings, surveyed.ranges), (0, 0, 0, 0));
    Ok(())
}
