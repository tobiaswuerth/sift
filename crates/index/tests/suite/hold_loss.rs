use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_index::collection::{Collection, forsaken};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::{Manifest, held_name};
use sift_store::totals::PageSum;
use sift_testkit::memory::spoil_openings;

use crate::harness::{Event, Seen, done, held_texts, is_read};
use crate::opening::listed;
use crate::rig::{FOLDER, Rig, Tested};

fn held_file(id: u64) -> PathBuf {
    Path::new(FOLDER).join(held_name(id))
}

fn holding(rig: &Rig) -> Result<(Collection, Vec<u64>), Box<dyn std::error::Error>> {
    let (collection, mut seen) = (rig.collection()?, Seen::default());
    for (number, name) in (1..).zip(["one", "two", "three"]) {
        let (path, text) = (format!("{name}.pdf"), format!("# {name}\nscanned"));
        done(&collection, &mut seen, &Event::Hold { path, text, pictures: vec![number, 9] })?;
    }
    for picture in [1, 2, 3, 9] {
        done(&collection, &mut seen, &Event::Read(BTreeSet::from([picture])))?;
    }
    let ids = collection.snapshot().manifest().holds.iter().map(|held| held.layer.id).collect();
    Ok((collection, ids))
}

fn paths(rig: &Rig, collection: &Collection) -> Result<Vec<String>, Failure> {
    Ok(held_texts(rig, collection)?.into_keys().collect())
}

fn assert_only_the_newest_is_held(rig: &Rig, collection: &Collection, lost: u64, before: &Manifest) -> Tested {
    let now = collection.snapshot();
    assert_eq!(paths(rig, collection)?, ["three.pdf"]);
    assert_eq!(now.damaged(), [Failure::Damaged(held_file(lost))]);
    let holds = before.holds.iter().rev().take(2).rev().copied().collect();
    let expected = Manifest { holds, listed: PageSum { documents: 1, pages: 2 }, lacking: true, ..before.clone() };
    assert_eq!(*now.manifest(), expected);
    Ok(())
}

#[test]
fn a_damaged_file_of_held_documents_costs_what_it_and_the_older_ones_held_when_a_store_is_opened() -> Tested {
    let rig = Rig::new();
    let (collection, ids) = holding(&rig)?;
    let (before, lost) = (collection.snapshot().manifest().clone(), *ids.get(3).ok_or("the second path")?);
    drop(collection);
    rig.files.faults.damage(&held_file(lost), 9);
    assert_only_the_newest_is_held(&rig, &rig.collection()?, lost, &before)
}

#[test]
fn a_file_of_held_documents_that_reads_wrong_twice_as_a_store_opens_costs_nothing() -> Tested {
    let rig = Rig::new();
    let (collection, ids) = holding(&rig)?;
    drop(collection);
    spoil_openings(&rig.files.faults, &held_name(*ids.first().ok_or("a layer")?), 2);
    let opened = rig.collection()?;
    assert_eq!(paths(&rig, &opened)?, ["one.pdf", "three.pdf", "two.pdf"]);
    assert_eq!((opened.snapshot().damaged(), opened.snapshot().manifest().lacking), ([].as_slice(), false));
    Ok(())
}

#[test]
fn a_file_of_held_documents_found_damaged_or_missing_later_is_forsaken_with_the_older_ones() -> Tested {
    let rig = Rig::new();
    let (collection, ids) = holding(&rig)?;
    let (before, lost) = (collection.snapshot().manifest().clone(), *ids.get(3).ok_or("the second path")?);
    let accused = Failure::Damaged(held_file(lost));
    assert!(!forsaken(&collection, &accused, rig.io().deadline), "a whole file is kept");
    rig.files.faults.damage(&held_file(lost), 9);
    assert!(forsaken(&collection, &accused, rig.io().deadline));
    assert_only_the_newest_is_held(&rig, &collection, lost, &before)?;
    let newest = held_file(*ids.last().ok_or("a layer")?);
    rig.files.remove(&newest)?;
    assert!(forsaken(&collection, &Failure::Missing(newest), rig.io().deadline));
    assert_eq!(paths(&rig, &collection)?, Vec::<String>::new());
    assert_eq!(collection.snapshot().manifest().listed, PageSum::default());
    Ok(())
}

#[test]
fn what_was_read_for_documents_that_lost_their_hold_is_still_there_when_they_are_held_again() -> Tested {
    let rig = Rig::new();
    let (collection, ids) = holding(&rig)?;
    drop(collection);
    rig.files.faults.damage(&held_file(*ids.last().ok_or("a layer")?), 9);
    let opened = rig.collection()?;
    assert_eq!(paths(&rig, &opened)?, Vec::<String>::new());
    done(&opened, &mut Seen::default(), &Event::Fold)?;
    let kept: Vec<u64> = (1..=9).filter(|number| is_read(&rig, &opened, *number).unwrap_or_default()).collect();
    assert_eq!(kept, [1, 2, 3, 9], "no page file is folded while the store lacks a part");
    Ok(())
}

#[test]
fn a_file_of_held_documents_that_no_manifest_names_is_swept_and_one_that_is_named_is_not() -> Tested {
    let rig = Rig::new();
    let (collection, ids) = holding(&rig)?;
    rig.files.write(&held_file(77), b"left by a kill")?;
    collection.files().sweep()?;
    let named: Vec<String> = ids.iter().map(u64::to_string).collect();
    assert_eq!(listed(&rig, "held")?, named);
    rig.files.write(&held_file(78), b"left by a kill")?;
    drop(collection);
    let again = Rig::over(Arc::new(rig.files.faults.restarted()));
    again.collection()?;
    assert_eq!(listed(&again, "held")?, named);
    Ok(())
}

#[test]
fn a_store_that_lacks_a_part_and_names_held_documents_alone_is_swept() -> Tested {
    let rig = Rig::new();
    let (collection, _) = holding(&rig)?;
    let kept = collection.snapshot().manifest().clone();
    collection.turn().publish(Manifest { pages: Vec::new(), lacking: true, ..kept })?;
    rig.files.write(&held_file(77), b"left by a kill")?;
    collection.files().sweep()?;
    assert_eq!(listed(&rig, "held")?.len(), 6);
    Ok(())
}

#[test]
fn a_document_that_enters_leaves_no_file_of_held_documents_behind() -> Tested {
    let rig = Rig::new();
    let (collection, mut seen) = (rig.collection()?, Seen::default());
    let text = "# One\nscanned".to_owned();
    done(&collection, &mut seen, &Event::Hold { path: "one.pdf".to_owned(), text: text.clone(), pictures: vec![1] })?;
    assert_eq!(listed(&rig, "held")?.len(), 2);
    done(&collection, &mut seen, &Event::HandOver(text))?;
    assert_eq!(listed(&rig, "held")?, Vec::<String>::new());
    Ok(())
}
