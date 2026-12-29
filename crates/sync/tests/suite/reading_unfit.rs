use std::sync::Arc;
use std::thread::scope;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::time::Deadline;
use sift_encode::Encoder;
use sift_store::records::{PageOutcome, ReadBy};
use sift_sync::held_counted::{HeldCounted, HoldsCounting, held_counted};
use sift_sync::lent::Lent;
use sift_testkit::clock::until;
use sift_testkit::converter::{DRAWN_AT_FIRST, Readout, lay};
use sift_testkit::encoder::Fake;
use sift_testkit::reader::PageLot;

use crate::nested::{Tested, outer};
use crate::paged::scan;
use crate::reading_rig::{
    ReadingRig, all, asked, back, begun, ended, failed, held, listed, reading_rig, records, sum, texts, texts_of,
};

const MANY: u64 = 150;
const MOST_HELD: usize = 128 << 20;
const WHY: &str = "the folder of the reading model is gone";

fn unfit(rig: ReadingRig) -> ReadingRig {
    ReadingRig { unread: Some(WHY.to_owned()), ..rig }
}

#[test]
fn a_reading_model_that_is_set_and_cannot_be_had_holds_the_scans_and_says_why_nothing_is_read() -> Tested {
    let rig = unfit(reading_rig(1)?);
    rig.scanned("a.aa", 2)?;
    rig.kit.tree.put("note.md", "about the ferry");
    let told = rig.read()?.reading;
    assert_eq!((told.held, told.ended, told.entered), (back(1, 2), Some(failed(WHY)), all(0)));
    assert_eq!((held(&rig)?, rig.kit.found("ferry")?.len()), (vec!["a.aa".to_owned()], 1));
    assert_eq!((rig.drawer.calls().len(), asked(&rig).len()), (0, 0));
    let rig = ReadingRig { unread: None, ..rig };
    assert_eq!((rig.read()?.reading.entered, texts(&rig, "a.aa")?), (all(2), texts_of("a.aa", 1..=2)));
    Ok(())
}

#[test]
fn the_pages_of_many_held_scans_are_told_as_at_most_with_the_words_and_counted_out_at_the_end() -> Tested {
    let rig = unfit(reading_rig(1)?);
    for number in 0..MANY {
        rig.scanned(&format!("scan{number:03}.aa"), 1)?;
    }
    assert_eq!(rig.read()?.reading.held, back(MANY, MANY));
    let first = locked(&rig.words).len();
    let told = rig.read()?.reading;
    assert_eq!((told.held, told.at_most), (back(MANY, MANY), false));
    let with_words = locked(&rig.words).get(first).map(|words| (words.reading.held, words.reading.at_most));
    assert_eq!(with_words, Some((back(MANY, MANY), true)), "the words do not wait until every scan is counted");
    Ok(())
}

#[test]
fn a_scan_with_more_text_than_a_hold_takes_is_refused_with_the_advice_to_split_it() -> Tested {
    let rig = reading_rig(1)?;
    let long = Readout { fields: Vec::new(), ..outer(&"a".repeat(MOST_HELD)) };
    lay(&rig.converter, "a.aa", vec![scan(long, 1, &[1])]);
    rig.kit.tree.put("a.aa", "the bytes of a.aa");
    let told = rig.read()?;
    let named: Vec<String> = told.failed.iter().map(|one| format!("{}: {}", one.path, one.reason)).collect();
    assert_eq!(named, ["a.aa: holds more text than sift keeps while its pages are read: split the file"]);
    assert_eq!((told.reading.held, held(&rig)?), (back(0, 0), Vec::<String>::new()));
    Ok(())
}

#[test]
fn a_refusal_stands_while_the_reading_model_that_is_set_cannot_be_had() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 1)?;
    rig.lot("a.aa", 1, PageLot::Refused)?;
    rig.read()?;
    let rig = unfit(rig);
    let told = rig.read()?.reading;
    assert_eq!((told.held, held(&rig)?, rig.converter.calls().len()), (back(0, 0), Vec::new(), 1));
    let outcomes: Vec<bool> =
        records(&rig, "a.aa")?.iter().map(|record| matches!(record.outcome, PageOutcome::Refused { .. })).collect();
    assert_eq!(outcomes, [true]);
    Ok(())
}

#[test]
fn everything_but_the_pages_is_told_before_the_last_of_them_is_read() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.holding("a.aa", &[2])?;
    rig.kit.tree.put("note.md", "about the ferry");
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("m"));
    let rig = ReadingRig { encoder: Some(Lent::kept(encoder)), ..rig };
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| !locked(&rig.settled).is_empty() || reading.is_finished());
        rig.line.let_go("a.aa", 2);
        ended(reading)
    })?;
    let told = locked(&rig.settled).clone();
    let seen: Vec<_> = told.iter().map(|one| (one.encoded, one.reading.held.documents, one.meaning.clone())).collect();
    assert_eq!(seen, [(1, 1, None)], "the note has its vector and the scan is held");
    assert_eq!((report.encoded > 1, report.reading.held, report.reading.entered), (true, back(0, 0), all(2)));
    Ok(())
}

#[test]
fn the_pages_left_of_held_documents_are_counted_from_the_store_as_the_sync_told_them() -> Tested {
    let rig = reading_rig(2)?;
    rig.scanned("a.aa", 3)?;
    rig.scanned("b.aa", 4)?;
    rig.holding("a.aa", &[3])?;
    rig.holding("b.aa", &[4])?;
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| asked(&rig).len() == 7 && listed(&rig) == sum(2, 7) || reading.is_finished());
        rig.line.recall().begin("a sync was asked for");
        ended(reading)
    })?;
    let told = told.reading.held;
    let (collection, clock) = (&rig.kit.collection, rig.kit.collection.clock());
    let longest = rig.readers().longest;
    let asked = |readers, drawing, until| HoldsCounting { by: Some(ReadBy { readers, longest }), drawing, until };
    let whole = held_counted(collection, &asked(rig.model, DRAWN_AT_FIRST, None))?;
    assert_eq!((whole, told.documents), (HeldCounted { held: told, whole: true }, 2));
    let another = held_counted(collection, &asked(ContentHash::default(), DRAWN_AT_FIRST, None))?;
    assert_eq!(another.held, back(2, 7), "nothing was read by a model that is not known");
    let newer = held_counted(collection, &asked(rig.model, DRAWN_AT_FIRST + 1, None))?;
    assert_eq!(newer.held, back(2, 7), "a sync draws every page again once pages are drawn otherwise");
    let late = Some(Deadline::within(clock, std::time::Duration::ZERO));
    let short = held_counted(collection, &asked(rig.model, DRAWN_AT_FIRST, late))?;
    assert_eq!((short.held, short.whole), (back(2, 7), false));
    Ok(())
}

#[test]
fn a_sync_says_at_once_that_only_pages_are_left_and_not_a_pace_later() -> Tested {
    let rig = ReadingRig { every: Duration::from_mins(1), ..reading_rig(1)? };
    rig.scanned("a.aa", 1)?;
    rig.holding("a.aa", &[1])?;
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| !locked(&rig.settled).is_empty() || reading.is_finished());
        rig.line.let_go("a.aa", 1);
        ended(reading)
    })?;
    assert_eq!(locked(&rig.settled).first().map(|report| report.reading.held), Some(back(1, 1)));
    assert_eq!(told.reading.entered, all(1));
    Ok(())
}
