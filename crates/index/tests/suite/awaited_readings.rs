use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::page::PageEnd;
use sift_index::collection::{Collection, forsaken};
use sift_index::entering::{self, Entering, PagesEntering, ReadingsMade, write_holds};
use sift_store::failure::Failure;
use sift_store::hold_changes::{HoldChanges, WrittenHolds};
use sift_store::manifest::held_name;
use sift_store::pages::readings_of;
use sift_store::readings::{PictureReading, ReadingStep};
use sift_store::records::{PageOutcome, PageRecord};
use sift_testkit::held::{held_path, hold};
use sift_testkit::memory::fail_a_read;
use sift_testkit::pages::{asked, page_read, read_step, unopened};

use crate::harness::{content, made, picture};
use crate::opening::listed;
use crate::rig::{FOLDER, Rig, Tested};

fn reading(number: u64) -> PictureReading {
    read_step(asked(picture(number)), ReadingStep::Outline, b"text")
}

fn published(
    collection: &Collection,
    holds: &HoldChanges,
    records: &[PageRecord],
) -> Result<Vec<u64>, Box<dyn std::error::Error>> {
    let (turn, readings) = (collection.turn(), [1, 2, 3].map(reading));
    let before = turn.snapshot();
    let mut manifest = before.manifest().clone();
    let after =
        entering::enter(collection, &before, &Entering { rows: &[], contents: &HashSet::new(), holds }, &mut manifest)?;
    let pictures = readings.iter().map(|reading| reading.key.asked.picture).collect();
    let of = |wanted: &BTreeSet<ContentHash>| made(&readings, wanted);
    let kept = after.enter_pages(
        collection,
        &PagesEntering { documents: &[], records, readings: ReadingsMade { pictures: &pictures, of: &of } },
        &mut manifest,
    )?;
    turn.publish(manifest)?;
    Ok((1..=3).filter(|number| kept.contains(&reading(*number).key)).collect())
}

fn stored(collection: &Collection) -> Result<Vec<u64>, Box<dyn std::error::Error>> {
    let (snapshot, io, mut stored) = (collection.snapshot(), collection.working(), Vec::new());
    for number in 1..=3 {
        let found = readings_of(snapshot.pages(), io, &asked(picture(number)))?;
        stored.extend((!found.is_empty()).then_some(number));
    }
    Ok(stored)
}

fn written(collection: &Collection, text: &str) -> Result<WrittenHolds, Box<dyn std::error::Error>> {
    let held = BTreeMap::from([(content(text), hold(content(text), &[picture(1)]))]);
    Ok(write_holds(collection, &held)?.ok_or("a written layer")?)
}

#[test]
fn a_reading_is_written_once_a_held_document_lists_its_picture_or_a_page_shows_it_and_never_before() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    assert_eq!(published(&collection, &HoldChanges::default(), &[])?, Vec::<u64>::new());
    assert_eq!(collection.snapshot().manifest().pages, []);
    let mut holds = HoldChanges::default();
    holds.hold_path(held_path("a.pdf", content("a")));
    holds.adopt(written(&collection, "a")?);
    assert_eq!(published(&collection, &holds, &[])?, [1], "listed by a hold that comes in the same state");
    assert_eq!(stored(&collection)?, [1]);
    let outcome = PageOutcome::Read { picture: picture(3), end: PageEnd::Whole };
    let shows = PageRecord { outcome, ..page_read(content("b"), 1, PageEnd::Whole) };
    assert_eq!(published(&collection, &HoldChanges::default(), &[shows])?, [1, 3], "shown by a page of a document");
    assert_eq!(stored(&collection)?, [1, 3]);
    Ok(())
}

#[test]
fn a_path_that_is_released_lets_its_document_go_with_the_last_of_its_holders() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let mut holds = HoldChanges::default();
    for path in ["a.pdf", "b.pdf"] {
        holds.hold_path(held_path(path, content("a")));
    }
    holds.adopt(written(&collection, "a")?);
    published(&collection, &holds, &[])?;
    for (path, left) in [("a.pdf", 1), ("c.pdf", 1), ("b.pdf", 0)] {
        let mut release = HoldChanges::default();
        release.release(path.to_owned());
        published(&collection, &release, &[])?;
        let snapshot = collection.snapshot();
        assert_eq!((snapshot.manifest().listed.documents, snapshot.manifest().listed.pages), (left, left), "{path}");
        let document = snapshot.holds().document(collection.working(), &content("a"))?;
        assert_eq!(document.map(|held| held.content), (left > 0).then(|| content("a")), "{path}");
    }
    Ok(())
}

fn nine_held(collection: &Collection, first: u64) -> Result<HoldChanges, Box<dyn std::error::Error>> {
    let (mut changes, mut holds) = (HoldChanges::default(), BTreeMap::new());
    for number in (first..).take(9) {
        let version = content(&format!("version {number}"));
        holds.insert(version, hold(version, &[picture(number.saturating_add(10))]));
        changes.hold_path(held_path(&format!("scan {number}.pdf"), version));
    }
    changes.adopt(write_holds(collection, &holds)?.ok_or("a written layer")?);
    Ok(changes)
}

#[test]
fn documents_that_were_written_together_stand_in_that_file_once_a_state_names_them() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let holds = nine_held(&collection, 1)?;
    let written = listed(&rig, "held")?;
    published(&collection, &holds, &[])?;
    let snapshot = collection.snapshot();
    assert_eq!((snapshot.manifest().listed.documents, snapshot.manifest().holds.len()), (9, 2));
    for number in 1..=9 {
        let converted =
            snapshot.holds().converted(collection.working(), &content(&format!("version {number}")), unopened)?;
        assert!(converted.is_some_and(|converted| converted.starts_with(b"the blocks of")), "{number}");
    }
    collection.files().sweep()?;
    let now = listed(&rig, "held")?;
    assert_eq!((written.len(), now.len(), written.iter().all(|file| now.contains(file))), (1, 2, true));
    Ok(())
}

#[test]
fn a_fold_of_held_documents_asks_for_room_and_waits_where_there_is_none() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    for first in [1, 10] {
        let holds = nine_held(&collection, first)?;
        published(&collection, &holds, &[])?;
    }
    let layers = || collection.snapshot().manifest().holds.len();
    let bytes: u64 = collection.snapshot().manifest().holds.iter().map(|held| held.layer.imprint.length).sum();
    let mut asked = Vec::new();
    for roomy in [false, true] {
        let turn = collection.turn();
        let before = turn.snapshot();
        let (mut manifest, whole) = (before.manifest().clone(), HashSet::new());
        let entering = Entering { rows: &[], contents: &whole, holds: &HoldChanges::default() };
        let after = entering::enter(&collection, &before, &entering, &mut manifest)?;
        after.fold(&collection, &mut manifest, &mut |needed| {
            asked.push(needed);
            Ok(roomy)
        })?;
        turn.publish(manifest)?;
        assert_eq!(layers(), if roomy { 1 } else { 4 });
    }
    assert_eq!(asked, [bytes, bytes], "what the four files hold");
    assert_eq!(collection.snapshot().manifest().listed.documents, 18);
    Ok(())
}

#[test]
fn a_damaged_file_of_holds_is_left_out_only_once_the_others_can_be_read() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    for path in ["a.pdf", "b.pdf"] {
        let mut holds = HoldChanges::default();
        holds.hold_path(held_path(path, content(path)));
        holds.adopt(written(&collection, path)?);
        published(&collection, &holds, &[])?;
    }
    let layers: Vec<u64> = collection.snapshot().manifest().holds.iter().map(|held| held.layer.id).collect();
    let [first, .., second] = layers.as_slice() else { return Err(format!("two files of holds: {layers:?}").into()) };
    let (damaged, deadline) = (Path::new(FOLDER).join(held_name(*first)), rig.io().deadline);
    rig.files.faults.damage(&damaged, 30);
    let accused = Failure::Damaged(damaged);
    let refused = Failure::Refused { path: held_name(*second).into(), reason: "is busy".to_owned() };
    fail_a_read(&rig.files.faults, &held_name(*second), refused);
    assert!(!forsaken(&collection, &accused, deadline), "nothing is left out on half a look");
    assert_eq!((collection.snapshot().manifest().holds.len(), collection.turn().losses()), (4, 0));
    assert!(forsaken(&collection, &accused, deadline));
    assert_eq!((collection.snapshot().damaged(), collection.turn().losses()), (&[accused][..], 1));
    Ok(())
}
