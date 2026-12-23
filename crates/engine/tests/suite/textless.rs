use std::error::Error;
use std::fs;

use sift_engine::call::Wait;
use sift_engine::engine::Engine;
use sift_engine::reply::{MOST_DOCUMENTS_NAMED, Textless, TextlessDocument};

use crate::rig::{Rig, Tested, status, sync};

const PARTLY: &str = "---\npages: 5\npages_without_text: 2\n---\n\nSome text.\n";
const BARE: &str = "---\npages: 3\npages_without_text: 3\n---\n";

fn synced(rig: &Rig, files: &[(&str, &str)]) -> Result<Engine, Box<dyn Error>> {
    let folder = rig.folder("notes", files)?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    Ok(engine)
}

fn textless(engine: &Engine, name: &str) -> Result<Textless, Box<dyn Error>> {
    let seen = status(engine)?;
    let detail = seen.collections.into_iter().find(|detail| detail.described.name == name);
    let mut found = detail.ok_or("the collection is shown")?.textless;
    found.named.sort_by(|one, other| one.path.cmp(&other.path));
    Ok(found)
}

fn document(path: &str, pages: u64, without: u64) -> TextlessDocument {
    TextlessDocument { path: path.to_owned(), pages, without }
}

fn whole(named: Vec<TextlessDocument>, pages: u64) -> Textless {
    let documents = u64::try_from(named.len()).unwrap_or(u64::MAX);
    Textless { documents, pages, named, whole: true, fault: None }
}

#[test]
fn a_document_with_pages_without_text_is_counted_whether_or_not_it_holds_text() -> Tested {
    let rig = Rig::new()?;
    let engine = synced(&rig, &[("partly.md", PARTLY), ("bare.md", BARE), ("plain.md", "amber\n")])?;
    let wanted = whole(vec![document("bare.md", 3, 3), document("partly.md", 5, 2)], 5);
    assert_eq!(textless(&engine, "notes")?, wanted);
    Ok(())
}

#[test]
fn files_of_the_same_bytes_are_each_a_document_with_its_own_pages() -> Tested {
    let rig = Rig::new()?;
    let engine = synced(&rig, &[("first.md", BARE), ("copy/second.md", BARE), ("partly.md", PARTLY)])?;
    let wanted =
        whole(vec![document("copy/second.md", 3, 3), document("first.md", 3, 3), document("partly.md", 5, 2)], 8);
    assert_eq!(textless(&engine, "notes")?, wanted);
    Ok(())
}

#[test]
fn a_collection_of_documents_without_any_text_alone_is_counted() -> Tested {
    let rig = Rig::new()?;
    let engine = synced(&rig, &[("bare.md", BARE)])?;
    assert_eq!(textless(&engine, "notes")?, whole(vec![document("bare.md", 3, 3)], 3));
    Ok(())
}

#[test]
fn a_field_that_is_zero_absent_or_no_number_does_not_count_a_document() -> Tested {
    let rig = Rig::new()?;
    let files = [
        ("zero.md", "---\npages: 5\npages_without_text: 0\n---\n\nzero\n"),
        ("some.md", "---\npages: 5\npages_without_text: some\n---\n\nsome\n"),
        ("negative.md", "---\npages_without_text: -1\n---\n\nnegative\n"),
        ("fraction.md", "---\npages_without_text: 2.5\n---\n\nfraction\n"),
        ("absent.md", "---\npages: 5\n---\n\nabsent\n"),
        ("bare-zero.md", "---\npages: 7\npages_without_text: 0\n---\n"),
        ("bare-absent.md", "---\npages: 8\n---\n"),
    ];
    let engine = synced(&rig, &files)?;
    assert_eq!(textless(&engine, "notes")?, whole(Vec::new(), 0));
    Ok(())
}

#[test]
fn the_pages_of_a_document_are_never_fewer_than_its_pages_without_text() -> Tested {
    let rig = Rig::new()?;
    let files = [
        ("fewer.md", "---\npages: 1\npages_without_text: 4\n---\n\nfewer\n"),
        ("untold.md", "---\npages_without_text: 6\n---\n\nuntold\n"),
    ];
    let engine = synced(&rig, &files)?;
    let wanted = whole(vec![document("fewer.md", 4, 4), document("untold.md", 6, 6)], 10);
    assert_eq!(textless(&engine, "notes")?, wanted);
    Ok(())
}

#[test]
fn twenty_of_the_counted_documents_are_named_and_all_are_counted() -> Tested {
    let rig = Rig::new()?;
    let names: Vec<String> = (0..25).map(|number| format!("note{number:02}.md")).collect();
    let texts: Vec<String> =
        (0..25).map(|number| format!("---\npages: 3\npages_without_text: 2\n---\n\nNote {number}.\n")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(String::as_str).zip(texts.iter().map(String::as_str)).collect();
    let engine = synced(&rig, &files)?;
    let found = textless(&engine, "notes")?;
    assert_eq!((found.documents, found.pages, found.whole, found.named.len()), (25, 50, true, MOST_DOCUMENTS_NAMED));
    assert_eq!(MOST_DOCUMENTS_NAMED, 20);
    let mut distinct = found.named.clone();
    distinct.dedup_by(|one, other| one.path == other.path);
    let wanted: Vec<TextlessDocument> =
        found.named.iter().filter(|one| names.contains(&one.path)).map(|one| document(&one.path, 3, 2)).collect();
    assert_eq!(distinct, wanted);
    Ok(())
}

#[test]
fn two_collections_are_counted_apart() -> Tested {
    let rig = Rig::new()?;
    let first = rig.folder("first", &[("partly.md", PARTLY)])?;
    let second = rig.folder("second", &[("bare.md", BARE), ("plain.md", "amber\n")])?;
    rig.add("first", &first)?;
    rig.add("second", &second)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    assert_eq!(textless(&engine, "first")?, whole(vec![document("partly.md", 5, 2)], 2));
    assert_eq!(textless(&engine, "second")?, whole(vec![document("bare.md", 3, 3)], 3));
    Ok(())
}

#[test]
fn a_removed_document_is_no_longer_counted_and_a_changed_one_has_its_new_numbers() -> Tested {
    let rig = Rig::new()?;
    let engine = synced(&rig, &[("partly.md", PARTLY), ("bare.md", BARE)])?;
    assert_eq!(textless(&engine, "notes")?.documents, 2);
    let folder = rig.folder("notes", &[("partly.md", "---\npages: 9\npages_without_text: 8\n---\n\nMore.\n")])?;
    fs::remove_file(folder.join("bare.md"))?;
    sync(&engine, &[], Wait::Words)?;
    assert_eq!(textless(&engine, "notes")?, whole(vec![document("partly.md", 9, 8)], 8));
    Ok(())
}

#[test]
fn a_document_removed_and_brought_back_is_counted_once() -> Tested {
    let rig = Rig::new()?;
    let engine = synced(&rig, &[("partly.md", PARTLY), ("plain.md", "amber\n")])?;
    let folder = rig.folder("notes", &[])?;
    fs::remove_file(folder.join("partly.md"))?;
    sync(&engine, &[], Wait::Words)?;
    assert_eq!(textless(&engine, "notes")?, whole(Vec::new(), 0));
    rig.folder("notes", &[("partly.md", PARTLY)])?;
    sync(&engine, &[], Wait::Words)?;
    assert_eq!(textless(&engine, "notes")?, whole(vec![document("partly.md", 5, 2)], 2));
    Ok(())
}

#[test]
fn documents_added_by_a_later_sync_are_counted_with_those_of_the_first() -> Tested {
    let rig = Rig::new()?;
    let engine = synced(&rig, &[("partly.md", PARTLY)])?;
    rig.folder("notes", &[("bare.md", BARE)])?;
    sync(&engine, &[], Wait::Words)?;
    let wanted = whole(vec![document("bare.md", 3, 3), document("partly.md", 5, 2)], 5);
    assert_eq!(textless(&engine, "notes")?, wanted);
    Ok(())
}
