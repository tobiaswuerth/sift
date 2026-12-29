use std::sync::Arc;
use std::thread::scope;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_encode::WorkerFault;
use sift_store::records::PageOutcome;
use sift_testkit::clock::until;
use sift_testkit::converter::lay;
use sift_testkit::drawer::DrawLot;

use crate::drawn_otherwise::hold_drawn;
use crate::nested::{Tested, outer};
use crate::paged::scan;
use crate::reading_rig::{
    ReadingRig, all, asked, begun, ended, held, reading_rig, records, refusals, stored, texts, texts_of,
};

fn like(rig: &ReadingRig, name: &str, number: u32, file: &str, shown: u32) {
    rig.drawer.page(name, number, DrawLot::Like { file: file.to_owned(), number: shown });
}

fn unread(rig: &ReadingRig) -> Tested {
    rig.line.outliner.turn_away(WorkerFault::Unreachable("is gone".to_owned()), 1, |_| true);
    rig.read()?;
    Ok(())
}

#[test]
fn a_picture_that_was_asked_from_a_file_that_changed_is_drawn_from_the_other_document_that_shows_it() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.scanned("b.aa", 3)?;
    rig.scanned("0.aa", 1)?;
    like(&rig, "b.aa", 3, "a.aa", 2);
    hold_drawn(&rig, &[("0.aa", 1), ("a.aa", 1), ("b.aa", 2)])?;
    locked(&rig.words).clear();
    let (tree, words) = (Arc::clone(&rig.kit.tree), Arc::clone(&rig.words));
    let change = move || {
        until(|| !locked(&words).is_empty());
        tree.put("a.aa", "other bytes of a.aa");
    };
    rig.drawer.at_page("0.aa", 1, Box::new(change));
    let report = rig.read()?;
    assert_eq!((report.reading.entered, held(&rig)?), (all(4), vec!["a.aa".to_owned()]));
    let expected = [texts_of("b.aa", 1..=2), texts_of("a.aa", [2])].concat();
    assert_eq!(texts(&rig, "b.aa")?, expected);
    Ok(())
}

#[test]
fn a_blank_page_of_a_held_document_stays_blank_under_another_reading_model() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.drawer.page("a.aa", 1, DrawLot::Blank);
    unread(&rig)?;
    assert_eq!(held(&rig)?, ["a.aa"]);
    let rig = ReadingRig { model: ContentHash::of(b"another reading model"), ..rig };
    let report = rig.read()?;
    assert_eq!((refusals(&rig, "a.aa")?, report.reading.entered), (Vec::new(), all(2)));
    assert_eq!(texts(&rig, "a.aa")?, texts_of("a.aa", [2]));
    Ok(())
}

#[test]
fn a_folder_that_lists_empty_keeps_the_documents_that_are_held_and_nothing_else() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    unread(&rig)?;
    rig.kit.tree.remove("a.aa");
    let failure = rig.read().err().map_or_default(|failure| failure.to_string());
    assert!(failure.contains("bring its files back"), "{failure}");
    assert_eq!(held(&rig)?, ["a.aa"]);
    Ok(())
}

#[test]
fn what_was_read_of_a_held_document_outlives_a_sync_without_a_reading_model_and_a_fold() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 4)?;
    rig.holding("a.aa", &[4])?;
    scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| stored(&rig, "a.aa", 1..=3).is_ok_and(|read| read.len() == 3) || reading.is_finished());
        rig.line.recall().begin("the engine is stopped");
        ended(reading)
    })?;
    rig.line.recall().end();
    rig.line.end();
    rig.readable("a.aa", 4)?;
    assert_eq!(stored(&rig, "a.aa", 1..=4)?.len(), 3);
    rig.kit.sync()?;
    assert_eq!((held(&rig)?, texts(&rig, "a.aa")?), (Vec::new(), texts_of("a.aa", 1..=3)));
    for number in 0..6 {
        lay(&rig.converter, "n.aa", vec![scan(outer(&format!("another note {number}")), 1, &[1])]);
        rig.kit.tree.put("n.aa", &format!("bytes {number}"));
        rig.kit.sync()?;
    }
    rig.kit.tree.remove("n.aa");
    assert_eq!(stored(&rig, "a.aa", 1..=4)?.len(), 3);
    let before = asked(&rig);
    let report = rig.read()?;
    assert_eq!((report.reading.entered.read, texts(&rig, "a.aa")?), (4, texts_of("a.aa", 1..=4)));
    assert_eq!(asked(&rig), before, "the layout of page 4 is stored too, so only its words are asked for");
    let owed = records(&rig, "a.aa")?.iter().any(|record| !matches!(record.outcome, PageOutcome::Read { .. }));
    assert!(!owed, "no page is owed any more");
    Ok(())
}

#[test]
fn a_page_that_can_no_longer_be_drawn_from_one_file_is_refused_for_that_file_alone() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 1)?;
    rig.scanned("b.aa", 2)?;
    like(&rig, "b.aa", 2, "a.aa", 1);
    unread(&rig)?;
    rig.drawer.page("a.aa", 1, DrawLot::Undrawn("is damaged".to_owned()));
    let report = rig.read()?;
    assert_eq!((report.reading.entered.read, report.reading.entered.refused), (2, 1));
    assert_eq!((refusals(&rig, "a.aa")?, refusals(&rig, "b.aa")?), (vec!["1: is damaged".to_owned()], Vec::new()));
    Ok(())
}
