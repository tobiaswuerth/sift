use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::markup::markdown;
use sift_core::rows::RowSet;
use sift_core::word_places::WordPlace;
use sift_index::collection::Collection;
use sift_index::merge::{Target, merged};
use sift_index::segment::{Cut, Derived, built};
use sift_index::snapshot::{Opened, Part};
use sift_index::texts::Texts;
use sift_index::words::Words;
use sift_store::failure::Failure;
use sift_store::manifest::{Manifest, lex_name, text_name};
use sift_testkit::seeded::Seeded;

use crate::lexicon::key;
use crate::rig::{LEX_TAGS, Rig, SectionList, Tested};
use crate::word_places::{RowsPlaced, TermsPlaced, assert_places, drawn_places, tabled};

const ENTRIES_PAST_ONE_LOAD: u32 = 135_000;
const KEYS_APART: u32 = 1 << 20;
const ROWS_OF_A_CONTENT: usize = 9;
const LONG_TERM: usize = 98;
const LONG_TERMS: u32 = 60;

struct Placed {
    rows: u32,
    of_a_content: usize,
    model: TermsPlaced,
}

struct Shelved {
    rig: Rig,
    collection: Collection,
    parts: Vec<Part>,
}

fn shelved(placed: &[Placed]) -> Result<Shelved, Box<dyn std::error::Error>> {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let mut segments = Vec::new();
    for (number, one) in placed.iter().enumerate() {
        let keys = u32::try_from(number)?.saturating_mul(KEYS_APART)..;
        let mut cuts = tabled(one.rows, &one.model)
            .into_iter()
            .zip(keys)
            .map(|(row, apart)| Cut {
                span: row.span,
                touched: row.touched,
                key: key(apart),
                terms: row.terms,
                marked: row.marked,
            })
            .peekable();
        let mut drafts = Vec::new();
        while cuts.peek().is_some() {
            let text = format!("segment {number} content {}", drafts.len());
            drafts.push(Derived {
                hash: ContentHash::of(text.as_bytes()),
                converted: markdown(&text),
                fields: Vec::new(),
                cuts: cuts.by_ref().take(one.of_a_content).collect(),
                convert: None,
            });
        }
        segments.push(built(&collection, collection.fresh(), drafts)?);
    }
    let parts = collection.turn().publish(Manifest { segments, ..Manifest::default() })?.parts().to_vec();
    Ok(Shelved { rig, collection, parts })
}

impl Shelved {
    fn merged(&self, parts: &[Part]) -> Result<Words, Failure> {
        let into = Target { segment: self.collection.fresh(), vectors: self.collection.fresh() };
        let borrowed: Vec<&Part> = parts.iter().collect();
        let done = merged(&self.collection, &borrowed, into, &BTreeSet::new())?;
        let path = self.collection.folder().join(lex_name(done.segment.id));
        Ok(self.rig.opened(&path.to_string_lossy())?.1)
    }

    fn sections(&self) -> Result<SectionList, Box<dyn std::error::Error>> {
        let part = self.parts.first().ok_or("a part")?;
        let sound = self.collection.folder().join(lex_name(part.opened.id));
        Ok(self.rig.sections(&sound.to_string_lossy(), &LEX_TAGS)?)
    }

    fn refusal(&self, path: &str, sections: &SectionList) -> Result<Option<Failure>, Box<dyn std::error::Error>> {
        let part = self.parts.first().ok_or("a part")?;
        let id = part.opened.id;
        self.rig.written(path, sections)?;
        let (rows, words) = self.rig.opened(path)?;
        let texts = Texts::open(self.rig.io(), &self.collection.folder().join(text_name(id)))?;
        let opened = Arc::new(Opened { id, texts, rows, words });
        Ok(self.merged(&[Part { opened, ..part.clone() }]).err())
    }
}

fn survivors(placed: &[Placed], dead: &[BTreeSet<u32>]) -> (TermsPlaced, u32) {
    let mut wanted = TermsPlaced::new();
    let mut next = 0;
    for (one, gone) in placed.iter().zip(dead) {
        for row in (0..one.rows).filter(|row| !gone.contains(row)) {
            for (term, places) in one.model.iter().filter_map(|(term, held)| Some((term, held.get(&row)?))) {
                wanted.entry(term.clone()).or_default().insert(next, places.clone());
            }
            next = next.saturating_add(1);
        }
    }
    (wanted, next)
}

fn drawn_segment(seeded: &mut Seeded, rows: u32) -> Placed {
    let mut model = TermsPlaced::new();
    for (term, one_in) in [("anchor", 1), ("buoy", 2), ("cable", 7), ("dock", 90)] {
        let mut held = RowsPlaced::new();
        for row in 0..rows {
            if seeded.below(one_in) == 0 {
                held.insert(row, drawn_places(seeded));
            }
        }
        model.insert(term.to_owned(), held);
    }
    Placed { rows, of_a_content: ROWS_OF_A_CONTENT, model }
}

#[test]
fn a_merge_keeps_every_place_of_every_live_row() -> Tested {
    let mut seeded = Seeded::new(31);
    let placed: Vec<Placed> = [300, 129, 410].map(|rows| drawn_segment(&mut seeded, rows)).into();
    let shelf = shelved(&placed)?;
    for every in [u64::MAX, 2, 5] {
        let dead: Vec<BTreeSet<u32>> = placed
            .iter()
            .map(|one| {
                let contents: BTreeSet<u32> = (0..one.rows.div_ceil(u32::try_from(ROWS_OF_A_CONTENT).unwrap_or(1)))
                    .filter(|_| every != u64::MAX && seeded.below(every) == 0)
                    .collect();
                (0..one.rows)
                    .filter(|row| contents.contains(&(row / u32::try_from(ROWS_OF_A_CONTENT).unwrap_or(1))))
                    .collect()
            })
            .collect();
        let parts: Vec<Part> = shelf
            .parts
            .iter()
            .zip(&dead)
            .map(|(part, gone)| {
                let mut set = RowSet::empty(part.opened.rows.count());
                for row in gone {
                    set.insert(*row);
                }
                Part { dead: Arc::new(set), ..part.clone() }
            })
            .collect();
        let words = shelf.merged(&parts)?;
        let (wanted, rows) = survivors(&placed, &dead);
        assert_places(&shelf.rig, &words, &wanted, &(0..rows).collect::<Vec<_>>())?;
    }
    Ok(())
}

#[test]
fn a_merge_of_a_list_longer_than_one_load_of_lots_keeps_every_place() -> Tested {
    let long: RowsPlaced =
        (0..ENTRIES_PAST_ONE_LOAD).map(|row| (row, vec![WordPlace { start: row % 61, span: 1 }])).collect();
    let after: RowsPlaced = (0..300).map(|row| (row, vec![WordPlace { start: row, span: 2 }])).collect();
    let placed = [
        Placed {
            rows: ENTRIES_PAST_ONE_LOAD,
            of_a_content: usize::MAX,
            model: TermsPlaced::from([("harbor".to_owned(), long), ("tide".to_owned(), after.clone())]),
        },
        Placed { rows: 300, of_a_content: usize::MAX, model: TermsPlaced::from([("harbor".to_owned(), after)]) },
    ];
    let shelf = shelved(&placed)?;
    let words = shelf.merged(&shelf.parts)?;
    let (wanted, rows) = survivors(&placed, &[BTreeSet::new(), BTreeSet::new()]);
    let asked: Vec<u32> = (0..rows).step_by(97).chain(131_000..132_100).chain(rows - 400..rows).collect();
    assert_places(&shelf.rig, &words, &wanted, &asked)
}

#[test]
fn a_merge_refuses_a_part_whose_heads_of_places_do_not_fit_its_places() -> Tested {
    let held: RowsPlaced = (0..400).map(|row| (row, vec![WordPlace { start: row, span: 1 }])).collect();
    let placed =
        [Placed { rows: 400, of_a_content: usize::MAX, model: TermsPlaced::from([("harbor".to_owned(), held)]) }];
    let shelf = shelved(&placed)?;
    for (case, byte) in [("offset-of-the-first", 0), ("offset-of-the-second", 9), ("entry-of-the-second", 17)] {
        let mut sections = shelf.sections()?;
        let heads = sections.iter_mut().find(|(tag, _)| tag == "word-place-heads").ok_or("the heads")?;
        let spot = heads.1.get_mut(byte).ok_or("a byte")?;
        *spot = spot.wrapping_add(1);
        let path = format!("{case}.lex");
        assert_eq!(shelf.refusal(&path, &sections)?, Some(Failure::Damaged(PathBuf::from(&path))), "{case}");
    }
    Ok(())
}

#[test]
fn a_merge_refuses_a_part_whose_lists_do_not_follow_one_another() -> Tested {
    let long = |number: u32| format!("{number:02}{}", "x".repeat(LONG_TERM));
    let once = |number: u32| RowsPlaced::from([(number, vec![WordPlace { start: number, span: 1 }])]);
    let model: TermsPlaced = (0..LONG_TERMS).map(|number| (long(number), once(number))).collect();
    let shelf = shelved(&[Placed { rows: LONG_TERMS, of_a_content: usize::MAX, model }])?;
    let mut sections = shelf.sections()?;
    let heads = sections.iter_mut().find(|(tag, _)| tag == "term-heads").ok_or("the heads of the terms")?;
    let [.., before, second_block] = heads.1.as_mut_slice() else { return Err("two bytes".into()) };
    assert!(*before < 0x80 && (1..0x80).contains(second_block), "{before} {second_block}");
    *second_block = 0;
    assert_eq!(shelf.refusal("back.lex", &sections)?, Some(Failure::Damaged(PathBuf::from("back.lex"))));
    Ok(())
}
