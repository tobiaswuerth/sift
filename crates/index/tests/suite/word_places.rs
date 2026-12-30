use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use sift_core::rows::RowSet;
use sift_core::word_places::WordPlace;
use sift_index::lex::Row;
use sift_index::partial_list::PartialList;
use sift_index::placed_rows::RowPlaces;
use sift_index::wording::{Weighted, Wording};
use sift_index::words::{List, Survey, Words};
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_store::manifest::{FORMAT, Manifest, Segment, name};
use sift_store::publish::publish;
use sift_testkit::memory::bytes_read;
use sift_testkit::seeded::Seeded;

use crate::lexicon::row;
use crate::rig::{FOLDER, LEX_TAGS, Rig, SectionList, Tested, lex_path, segment};

const PLACE_ROUNDS: u64 = 12;
const PLACED_TABLE_ROWS: u32 = 700;
const FORMAT_BEFORE_PLACES: u64 = 21;
const TWO_HUNDRED_WORDS_BYTES: usize = 217;

pub(crate) type RowsPlaced = BTreeMap<u32, Vec<WordPlace>>;
pub(crate) type TermsPlaced = BTreeMap<String, RowsPlaced>;

pub(crate) fn drawn_places(seeded: &mut Seeded) -> Vec<WordPlace> {
    let count = match seeded.below(8) {
        0 => 0,
        1..=4 => 1,
        5 | 6 => 3,
        _ => 40,
    };
    let mut places = BTreeSet::new();
    let mut start = 0_u32;
    for _ in 0..count {
        let step = match seeded.below(6) {
            0 => 0,
            1 => 63,
            2 => 64,
            3 => u32::try_from(seeded.below(100_000)).unwrap_or(0),
            _ => u32::try_from(seeded.below(9)).unwrap_or(0),
        };
        start = start.saturating_add(step);
        let span = if seeded.below(4) == 0 { u32::try_from(seeded.below(300)).unwrap_or(0) } else { 1 };
        places.insert(WordPlace { start, span });
    }
    places.into_iter().collect()
}

pub(crate) fn placed_row(number: u32, terms: &[(String, Vec<WordPlace>)]) -> Row {
    let weighted = terms.iter().map(|(text, places)| Weighted {
        text: text.clone(),
        impact: 7,
        places: places.iter().copied().collect(),
    });
    Row { terms: Wording::of(weighted.collect()), ..row(0, 1, number, &[]) }
}

pub(crate) fn tabled(table: u32, model: &TermsPlaced) -> Vec<Row> {
    let held = |number: u32| {
        let terms = model.iter().filter_map(|(term, rows)| Some((term.clone(), rows.get(&number)?.clone())));
        placed_row(number, &terms.collect::<Vec<_>>())
    };
    (0..table).map(held).collect()
}

pub(crate) fn places_among(io: Io<'_>, list: List, rows: &[u32], survey: &Survey) -> Result<RowPlaces, Failure> {
    let table = rows.iter().max().map_or(0, |last| last.saturating_add(1));
    let mut open = RowSet::empty(table);
    for row in rows {
        open.insert(*row);
    }
    let mut partial = PartialList::unread(list, table);
    partial.read_among(io, &open, survey)?;
    partial.places(io, rows, survey)
}

fn read_places(rig: &Rig, list: List, rows: &[u32]) -> Result<Vec<Vec<WordPlace>>, Failure> {
    let found = places_among(rig.io(), list, rows, &Survey::default())?;
    Ok((0..rows.len()).map(|nth| found.of(nth).to_vec()).collect())
}

pub(crate) fn assert_places(rig: &Rig, words: &Words, model: &TermsPlaced, rows: &[u32]) -> Tested {
    for (term, held) in model.iter().filter(|(_, held)| !held.is_empty()) {
        let wanted: Vec<Vec<WordPlace>> = rows.iter().map(|row| held.get(row).cloned().unwrap_or_default()).collect();
        let whole = words.list(rig.io(), term)?.ok_or("a list")?;
        assert_eq!(read_places(rig, whole, rows)?, wanted, "{term} listed");
        let bounded = words.bounds(rig.io(), term, &Survey::default())?.ok_or("bounds")?;
        assert_eq!(read_places(rig, bounded, rows)?, wanted, "{term} bounded");
    }
    Ok(())
}

fn spread(seeded: &mut Seeded, table: u32, entries: u32) -> RowsPlaced {
    let mut held = RowsPlaced::new();
    while held.len() < usize::try_from(entries).unwrap_or(0) {
        let row = u32::try_from(seeded.below(u64::from(table))).unwrap_or(0);
        held.entry(row).or_insert_with(|| drawn_places(seeded));
    }
    held
}

#[test]
fn places_read_for_rows_asked_in_any_order_are_those_the_rows_were_written_with() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(779);
    for round in 0..PLACE_ROUNDS {
        let mut model = TermsPlaced::new();
        for (number, entries) in [1, 127, 128, 129, 255, 256, 257, 5].into_iter().enumerate() {
            model.insert(format!("term{number}"), spread(&mut seeded, PLACED_TABLE_ROWS, entries));
        }
        let drawn = u32::try_from(seeded.below(600)).unwrap_or(0).saturating_add(1);
        model.insert("drawn".to_owned(), spread(&mut seeded, PLACED_TABLE_ROWS, drawn));
        let path = format!("placed-{round}.lex");
        rig.lexed(&path, tabled(PLACED_TABLE_ROWS, &model))?;
        let (_, words) = rig.opened(&path)?;
        let asked: Vec<u32> =
            (0..90).map(|_| u32::try_from(seeded.below(u64::from(PLACED_TABLE_ROWS) + 60)).unwrap_or(0)).collect();
        let repeated: Vec<u32> = asked.iter().chain(asked.iter().rev()).copied().collect();
        assert_places(&rig, &words, &model, &repeated)?;
        assert_places(&rig, &words, &model, &(0..PLACED_TABLE_ROWS).rev().collect::<Vec<_>>())?;
    }
    Ok(())
}

#[test]
fn a_list_that_ends_beside_a_multiple_of_128_entries_keeps_every_place() -> Tested {
    let rig = Rig::new();
    let mut seeded = Seeded::new(128);
    for entries in [1, 127, 128, 129, 255, 256, 257, 383, 384, 385] {
        let held: RowsPlaced = (0..entries).map(|row| (row, drawn_places(&mut seeded))).collect();
        let model = TermsPlaced::from([("harbor".to_owned(), held)]);
        let path = format!("edge-{entries}.lex");
        rig.lexed(&path, tabled(entries, &model))?;
        let (_, words) = rig.opened(&path)?;
        assert_places(&rig, &words, &model, &(0..=entries).collect::<Vec<_>>())?;
        assert_places(&rig, &words, &model, &[entries.saturating_sub(1)])?;
    }
    Ok(())
}

#[test]
fn a_place_that_starts_where_another_does_and_spans_more_is_kept_beside_it() -> Tested {
    let rig = Rig::new();
    let places: Vec<WordPlace> =
        [(0, 1), (0, 2), (0, 3), (5, 1), (5, 9), (200, 4)].map(|(start, span)| WordPlace { start, span }).into();
    let held =
        RowsPlaced::from([(0, places), (1, Vec::new()), (2, vec![WordPlace { start: u32::MAX, span: u32::MAX }])]);
    let model = TermsPlaced::from([("tide".to_owned(), held)]);
    rig.lexed("spans.lex", tabled(3, &model))?;
    let (_, words) = rig.opened("spans.lex")?;
    assert_places(&rig, &words, &model, &[2, 1, 0])
}

fn even_table() -> TermsPlaced {
    let places = vec![WordPlace { start: 3, span: 1 }, WordPlace { start: 10, span: 1 }];
    let held: RowsPlaced = (0..1000).map(|row| (row, places.clone())).collect();
    TermsPlaced::from([("harbor".to_owned(), held)])
}

#[test]
fn places_of_a_few_rows_read_only_the_lots_that_hold_them() -> Tested {
    let rig = Rig::new();
    rig.lexed("even.lex", tabled(1000, &even_table()))?;
    let (_, words) = rig.opened("even.lex")?;
    let cases: [(&[u32], u64, u64); 4] =
        [(&[], 0, 0), (&[700, 5, 6], 2, 512), (&[0, 127, 1, 127], 1, 256), (&[999, 2000], 1, 208)];
    for (rows, reads, bytes) in cases {
        let survey = Survey::default();
        places_among(rig.io(), words.list(rig.io(), "harbor")?.ok_or("the list")?, rows, &survey)?;
        let surveyed = survey.surveyed();
        assert_eq!((surveyed.reads, surveyed.bytes), (reads, bytes), "{rows:?}");
    }
    Ok(())
}

fn spoiled(rig: &Rig, path: &str, tags: &[&str]) -> Tested {
    let sections = rig.sections(path, tags)?;
    let file = rig.io().whole(Path::new(path))?;
    for (tag, held) in sections {
        let from = file.windows(held.len()).position(|window| window == held).ok_or("the section in the file")?;
        for spot in (from..).take(held.len()) {
            rig.files.faults.damage(Path::new(path), spot);
        }
        assert_ne!(rig.io().whole(Path::new(path))?, file, "{tag}");
    }
    Ok(())
}

#[test]
fn a_lookup_that_asks_for_no_places_reads_no_byte_of_their_sections() -> Tested {
    let rig = Rig::new();
    let model = even_table();
    rig.lexed("quiet.lex", tabled(1000, &model))?;
    spoiled(&rig, "quiet.lex", &["word-places", "word-place-heads"])?;
    let (table, words) = rig.opened("quiet.lex")?;
    let survey = Survey::default();
    let before = bytes_read(&rig.files.faults);
    let list = words.bounds(rig.io(), "harbor", &survey)?.ok_or("the list")?;
    let mut hits = 0;
    for head in &list.heads {
        hits += list.range(rig.io(), head, &survey)?.len();
    }
    let dead = sift_core::rows::RowSet::empty(table.count());
    assert_eq!((hits, list.live(rig.io(), &dead, &survey)?, words.held(rig.io(), "harbor")?), (1000, 1000, 1000));
    assert_eq!(words.list(rig.io(), "harbor")?.ok_or("the list")?.rows().count(), 1000);
    assert!(bytes_read(&rig.files.faults) > before);
    let asked = places_among(rig.io(), list, &[5], &survey).map(|found| found.of(0).len());
    assert_eq!(asked, Err(Failure::Damaged(PathBuf::from("quiet.lex"))));
    Ok(())
}

fn every_place(rig: &Rig, path: &str, rows: &[u32]) -> Result<Vec<Vec<WordPlace>>, Failure> {
    let (_, words) = rig.opened(path)?;
    let list = words.list(rig.io(), "harbor")?.ok_or_else(|| Failure::Missing(PathBuf::from(path)))?;
    read_places(rig, list, rows)
}

#[test]
fn a_section_of_places_cut_short_is_refused_as_damaged() -> Tested {
    let rig = Rig::new();
    rig.lexed("whole.lex", tabled(1000, &even_table()))?;
    let sound = rig.sections("whole.lex", &LEX_TAGS)?;
    let rows: Vec<u32> = (0..1000).collect();
    for tag in ["word-places", "word-place-heads"] {
        let mut sections: SectionList = sound.clone();
        sections.iter_mut().filter(|(name, _)| name == tag).for_each(|(_, held)| {
            held.pop();
        });
        let path = format!("cut-{tag}.lex");
        rig.written(&path, &sections)?;
        let refused = every_place(&rig, &path, &rows).err().ok_or("a refusal")?;
        assert_eq!(refused, Failure::Damaged(PathBuf::from(&path)), "{tag}");
        let sentence =
            format!("{path} is damaged: the next sync derives what it held anew, as a store holds derived data only");
        assert_eq!(refused.to_string(), sentence);
    }
    Ok(())
}

#[test]
fn any_byte_of_a_section_of_places_damaged_on_disk_is_refused_and_never_answered_wrongly() -> Tested {
    let rig = Rig::new();
    let held: RowsPlaced = (0..300).map(|row| (row, vec![WordPlace { start: row % 70, span: 1 }])).collect();
    rig.lexed("sound.lex", tabled(300, &TermsPlaced::from([("harbor".to_owned(), held)])))?;
    let file = rig.io().whole(Path::new("sound.lex"))?;
    let rows: Vec<u32> = (0..300).collect();
    for (tag, section) in rig.sections("sound.lex", &["word-places", "word-place-heads"])? {
        let from = file.windows(section.len()).position(|window| window == section).ok_or("the section in the file")?;
        for spot in (from..).take(section.len()) {
            rig.files.write(Path::new(&format!("flipped-{spot}.lex")), &file)?;
            rig.files.faults.damage(Path::new(&format!("flipped-{spot}.lex")), spot);
            let flipped = format!("flipped-{spot}.lex");
            let read = every_place(&rig, &flipped, &rows);
            assert_eq!(read, Err(Failure::Damaged(PathBuf::from(&flipped))), "{tag}");
        }
    }
    Ok(())
}

#[test]
fn a_store_of_the_format_without_places_is_refused_and_told_to_sync_anew() -> Tested {
    let rig = Rig::new();
    let folder = Path::new(FOLDER);
    let older = Manifest {
        number: 3,
        source: "notes".to_owned(),
        next: 9,
        format: FORMAT_BEFORE_PLACES,
        segments: vec![Segment { id: 1, rows: 4, ..Segment::default() }],
        ..Manifest::default()
    };
    publish(rig.files.as_ref(), folder, &older)?.settle()?;
    assert_ne!(FORMAT, FORMAT_BEFORE_PLACES);
    assert_eq!(
        rig.collection().err(),
        Some(Failure::Refused {
            path: folder.join(name(3)),
            reason: "the store is of another format: delete it and sync anew".to_owned(),
        })
    );
    Ok(())
}

#[test]
fn the_places_of_a_passage_of_200_words_take_the_bytes_recorded() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let text = Seeded::new(200).words(200);
    assert_eq!(text.split_whitespace().count(), 200);
    let made = segment(&collection, &[&text])?;
    let path = lex_path(made.id);
    let sections = rig.sections(&path.to_string_lossy(), &["word-places"])?;
    let bytes = sections.first().map_or(0, |(_, held)| held.len());
    assert_eq!((made.rows, bytes), (1, TWO_HUNDRED_WORDS_BYTES));
    Ok(())
}

pub(crate) fn evenly_placed(rows: u32, places: u32) -> TermsPlaced {
    let stood: Vec<WordPlace> = (0..places).map(|start| WordPlace { start, span: 1 }).collect();
    let held: RowsPlaced = (0..rows).map(|row| (row, stood.clone())).collect();
    TermsPlaced::from([("harbor".to_owned(), held.clone()), ("quay".to_owned(), held)])
}

pub(crate) fn with_bytes(
    rig: &Rig,
    tag: &str,
    spot: usize,
    bytes: &[u8],
) -> Result<String, Box<dyn std::error::Error>> {
    let mut sections: SectionList = rig.sections("even.lex", &LEX_TAGS)?;
    let held = sections.iter_mut().find(|(name, _)| name == tag).ok_or("the section")?;
    held.1.get_mut(spot..spot.saturating_add(bytes.len())).ok_or("the bytes")?.copy_from_slice(bytes);
    let path = format!("{tag}-{spot}.lex");
    rig.written(&path, &sections)?;
    Ok(path)
}

#[test]
fn a_place_marked_as_joined_and_as_the_last_of_its_entry_is_refused_as_damaged() -> Tested {
    let rig = Rig::new();
    rig.lexed("even.lex", tabled(1, &evenly_placed(1, 4)))?;
    let places = rig.sections("even.lex", &["word-places"])?;
    assert_eq!(places.first().map(|(_, held)| held.as_slice()), Some(&[2, 2, 2, 3, 2, 2, 2, 3][..]));
    let path = with_bytes(&rig, "word-places", 1, &[1, 3, 1])?;
    assert_eq!(every_place(&rig, &path, &[0]), Err(Failure::Damaged(PathBuf::from(&path))));
    Ok(())
}

#[test]
fn a_lot_of_places_longer_than_its_entries_is_refused_as_damaged() -> Tested {
    let rig = Rig::new();
    rig.lexed("even.lex", tabled(3, &evenly_placed(3, 2)))?;
    let path = with_bytes(&rig, "word-places", 0, &[3])?;
    assert_eq!(every_place(&rig, &path, &[0]), Err(Failure::Damaged(PathBuf::from(&path))));
    assert_eq!(
        every_place(&rig, "even.lex", &[0])?,
        [[WordPlace { start: 0, span: 1 }, WordPlace { start: 1, span: 1 }]]
    );
    Ok(())
}

#[test]
fn a_list_said_to_begin_inside_an_entry_is_refused_as_damaged_when_its_bounds_are_read() -> Tested {
    let rig = Rig::new();
    rig.lexed("even.lex", tabled(3, &evenly_placed(3, 2)))?;
    let heads = rig.sections("even.lex", &["term-heads"])?;
    let (_, held) = heads.first().ok_or("the heads of the terms")?;
    assert_eq!(held.last(), Some(&0));
    let path = with_bytes(&rig, "term-heads", held.len().saturating_sub(1), &[1])?;
    let (_, words) = rig.opened(&path)?;
    let refused = words.bounds(rig.io(), "harbor", &Survey::default()).err();
    assert_eq!(refused, Some(Failure::Damaged(PathBuf::from(&path))));
    Ok(())
}
