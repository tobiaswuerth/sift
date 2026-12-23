use sift_core::rows::RowSet;
use sift_core::wire::Writer;
use sift_index::lex::Row;
use sift_index::words::{Survey, Surveyed};
use sift_store::failure::Failure;

use crate::lexicon::row;
use crate::rig::{LEX_TAGS, Rig, Tested};

const LARGEST_RANGE: u64 = 33_554_431;

fn alphas(count: u32) -> Vec<Row> {
    (0..count).map(|number| row(0, number, number, &[("alpha", 9)])).collect()
}

struct Forged<'a> {
    held: u64,
    heads: &'a [u8],
    hits: u64,
}

fn forged(rig: &Rig, name: &str, forged: &Forged<'_>) -> Result<(), Failure> {
    let mut terms = Writer::default();
    terms.number(0);
    terms.text("alpha");
    terms.number(forged.held);
    terms.number(u64::try_from(forged.heads.len()).unwrap_or(u64::MAX));
    terms.number(forged.hits);
    let terms = terms.finish();
    let mut sections = rig.sections("sound.lex", &LEX_TAGS)?;
    for (tag, bytes) in &mut sections {
        match tag.as_str() {
            "terms" => bytes.clone_from(&terms),
            "heads" => *bytes = forged.heads.to_vec(),
            _ => {}
        }
    }
    rig.written(name, &sections)
}

fn heads_of(rig: &Rig) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let sections = rig.sections("sound.lex", &LEX_TAGS)?;
    Ok(sections.into_iter().find(|(tag, _)| tag == "heads").map(|(_, bytes)| bytes).ok_or("the heads")?)
}

#[test]
fn a_counted_list_is_the_list_and_its_survey_counts_the_bytes_read_and_the_postings() -> Tested {
    let rig = Rig::new();
    rig.lexed("sound.lex", alphas(130))?;
    let (_, words) = rig.opened("sound.lex")?;
    let survey = Survey::default();
    let plain = words.list(rig.io(), "alpha")?.ok_or("the list")?;
    let counted = words.list_counted(rig.io(), "alpha", &survey)?.ok_or("the counted list")?;
    let ranges = |heads: &[sift_index::words::RangeHead]| -> Vec<u32> { heads.iter().map(|head| head.range).collect() };
    assert_eq!((counted.held, ranges(&counted.heads), &counted.bytes), (130, ranges(&plain.heads), &plain.bytes));
    assert_eq!((ranges(&counted.heads), counted.bytes.len()), (vec![0, 1], 260));
    assert_eq!(survey.surveyed(), Surveyed { postings: 130, scored: 0, bytes: 266, ranges: 0, pointers: 0, reads: 0 });
    assert_eq!(words.list_counted(rig.io(), "absent", &survey)?.map(|list| list.held), None);
    Ok(())
}

#[test]
fn the_live_hits_of_a_list_are_those_whose_rows_are_not_dead() -> Tested {
    let rig = Rig::new();
    rig.lexed("sound.lex", alphas(130))?;
    let (_, words) = rig.opened("sound.lex")?;
    let survey = Survey::default();
    let mut dead = RowSet::empty(130);
    for row in [0, 5, 129] {
        dead.insert(row);
    }
    let whole = words.list(rig.io(), "alpha")?.ok_or("the list")?;
    let bounded = words.bounds(rig.io(), "alpha", &survey)?.ok_or("the bounded list")?;
    assert_eq!(whole.live(rig.io(), &dead, &survey)?, 127);
    assert_eq!(bounded.live(rig.io(), &dead, &survey)?, 127);
    assert_eq!(whole.live(rig.io(), &RowSet::empty(130), &survey)?, 130);
    Ok(())
}

#[test]
fn a_survey_counts_each_pointer_it_is_told_of() {
    let survey = Survey::default();
    survey.note_pointer();
    survey.note_pointer();
    assert_eq!(survey.surveyed(), Surveyed { postings: 0, scored: 0, bytes: 0, ranges: 0, pointers: 2, reads: 0 });
}

#[test]
fn bounds_whose_term_counts_another_number_of_hits_or_bytes_than_its_heads_are_damaged() -> Tested {
    let rig = Rig::new();
    rig.lexed("sound.lex", alphas(1))?;
    let heads = heads_of(&rig)?;
    let cases = [
        ("same.lex", Forged { held: 1, heads: &heads, hits: 2 }, Ok(Some(1))),
        ("held.lex", Forged { held: 2, heads: &heads, hits: 2 }, Err(Failure::Damaged("held.lex".into()))),
        ("hits.lex", Forged { held: 1, heads: &heads, hits: 4 }, Err(Failure::Damaged("hits.lex".into()))),
    ];
    for (name, case, expected) in cases {
        forged(&rig, name, &case)?;
        let (_, words) = rig.opened(name)?;
        let read = words.bounds(rig.io(), "alpha", &Survey::default());
        assert_eq!(read.map(|found| found.map(|list| list.held)), expected, "{name}");
    }
    Ok(())
}

fn ranged(last: u64) -> Vec<u8> {
    let mut heads = Writer::default();
    heads.number(0);
    heads.byte(127);
    heads.byte(9);
    heads.number(last);
    heads.byte(0);
    heads.byte(9);
    heads.finish()
}

#[test]
fn a_list_reaches_the_largest_range_a_row_number_can_name_and_no_further() -> Tested {
    let rig = Rig::new();
    rig.lexed("sound.lex", alphas(129))?;
    let (most, past) = (ranged(LARGEST_RANGE), ranged(LARGEST_RANGE + 1));
    forged(&rig, "most.lex", &Forged { held: 129, heads: &most, hits: 258 })?;
    forged(&rig, "past.lex", &Forged { held: 129, heads: &past, hits: 258 })?;
    let (_, reaching) = rig.opened("most.lex")?;
    let list = reaching.list(rig.io(), "alpha")?.ok_or("the list")?;
    assert_eq!(list.heads.iter().map(|head| u64::from(head.range)).collect::<Vec<u64>>(), [0, LARGEST_RANGE]);
    let (_, beyond) = rig.opened("past.lex")?;
    let read = beyond.list(rig.io(), "alpha").map(|found| found.map(|whole| whole.held));
    assert_eq!(read, Err(Failure::Damaged("past.lex".into())));
    Ok(())
}
