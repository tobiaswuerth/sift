use std::time::Duration;

use sift_convert::ConvertFault;
use sift_core::num::wide;
use sift_index::collection::forsaken;
use sift_proto::readout::{Body, Readout};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::{name, pages_name, text_name};
use sift_sync::Plan;
use sift_sync::report::Report;
use sift_testkit::converter::{nest, pass, stop_on, turn_after};
use sift_testkit::kit::Kit;

use crate::lossless::lines;
use crate::nested::{Tested, inner, outer, pack, rig};
use crate::paged::{assert_pages_add_up, scan};
use crate::refused::reopened;
use crate::support::{plan, run};

const DENIED: &str = "access is denied";

fn row_a_segment(kit: &Kit) -> Result<Report, Failure> {
    run(kit, Plan { converter: kit.converter.clone(), ..plan(1, Duration::from_secs(60)) })
}

fn lose(kit: &Kit, path: &str) -> Tested {
    let (snapshot, io) = (kit.collection.snapshot(), kit.collection.working());
    let entry = snapshot.catalog().get(io, path)?.ok_or("a row")?;
    let seat = snapshot.place(io, entry.state.content().ok_or("a content")?)?.ok_or("a place")?;
    give_up(kit, usize::try_from(seat.part)?)
}

pub(crate) fn give_up(kit: &Kit, place: usize) -> Tested {
    let segment = kit.collection.snapshot().manifest().segments.get(place).ok_or("a segment")?.id;
    let file = kit.collection.folder().join(text_name(segment));
    kit.files.faults.damage(&file, 30);
    assert!(forsaken(&kit.collection, &Failure::Damaged(file), kit.collection.working().deadline));
    Ok(())
}

fn lacking(kit: &Kit) -> bool {
    kit.collection.snapshot().manifest().lacking
}

fn two_notes() -> Tested<Kit> {
    let kit = Kit::new()?;
    kit.tree.put("notes/old.txt", "an old granite note");
    kit.tree.put("new.txt", "a new basalt note");
    row_a_segment(&kit)?;
    lose(&kit, "notes/old.txt")?;
    assert_eq!((lacking(&kit), kit.found("granite")?.len(), kit.found("basalt")?.len()), (true, 0, 1));
    Ok(kit)
}

#[test]
fn a_file_that_cannot_be_read_while_a_store_is_healed_is_read_by_the_next_sync() -> Tested {
    let kit = two_notes()?;
    kit.tree.refuse(&["notes/old.txt"]);
    let report = row_a_segment(&kit)?;
    let told: Vec<&str> = report.failed.iter().map(|failed| failed.reason.as_str()).collect();
    assert_eq!((lacking(&kit), told.len(), told.concat().ends_with(DENIED)), (true, 1, true));
    kit.tree.refuse(&[]);
    row_a_segment(&kit)?;
    assert_eq!((lacking(&kit), kit.found("granite")?), (false, vec!["kit/notes/old.txt:1-1".to_owned()]));
    Ok(())
}

#[test]
fn a_folder_that_cannot_be_listed_while_a_store_is_healed_leaves_the_mark_for_the_next_sync() -> Tested {
    for (folder, listed) in [("notes", true), ("", false)] {
        let kit = two_notes()?;
        kit.tree.refuse(&[folder]);
        assert_eq!((row_a_segment(&kit).is_ok(), lacking(&kit)), (listed, true));
        kit.tree.refuse(&[]);
        row_a_segment(&kit)?;
        assert_eq!((lacking(&kit), kit.found("granite")?.len(), kit.found("basalt")?.len()), (false, 1, 1));
    }
    Ok(())
}

#[test]
fn a_file_of_records_that_cannot_be_read_while_a_store_is_healed_keeps_no_record_from_being_found() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("log.jsonl", &lines(&["granite first", "basalt second"]));
    row_a_segment(&kit)?;
    lose(&kit, "log.jsonl#1")?;
    kit.tree.refuse(&["log.jsonl"]);
    row_a_segment(&kit)?;
    assert_eq!((lacking(&kit), kit.found("granite")?.len()), (true, 0));
    kit.tree.refuse(&[]);
    row_a_segment(&kit)?;
    assert_eq!((lacking(&kit), kit.found("granite")?.len(), kit.found("basalt")?.len()), (false, 1, 1));
    Ok(())
}

#[test]
fn a_document_inside_a_file_that_the_worker_could_not_take_is_found_again_though_the_files_own_text_was_held() -> Tested
{
    let (fake, kit) = rig()?;
    pack(&fake, &kit, vec![outer("granite outer"), inner("one.md", "basalt first"), inner("two.md", "slate second")]);
    turn_after(&fake, 1);
    row_a_segment(&kit)?;
    lose(&kit, "pack.aa#one.md")?;
    stop_on(&fake, "pack.aa", ConvertFault::Unreachable("the convert worker could not be reached".to_owned()));
    row_a_segment(&kit)?;
    assert_eq!((lacking(&kit), kit.found("granite")?.len(), kit.found("basalt")?.len()), (true, 1, 0));
    pass(&fake, "pack.aa");
    row_a_segment(&kit)?;
    assert_eq!((lacking(&kit), kit.found("granite")?.len(), kit.found("basalt")?.len()), (false, 1, 1));
    Ok(())
}

#[test]
fn a_store_is_healed_though_a_file_whose_text_it_holds_cannot_be_read() -> Tested {
    let kit = two_notes()?;
    kit.tree.refuse(&["new.txt"]);
    row_a_segment(&kit)?;
    assert_eq!((lacking(&kit), kit.found("granite")?.len(), kit.found("basalt")?.len()), (false, 1, 1));
    Ok(())
}

#[test]
fn a_store_is_healed_though_a_file_cannot_be_read_whose_lost_text_another_file_brings_again() -> Tested {
    let kit = two_notes()?;
    kit.tree.put("twin.txt", "an old granite note");
    kit.tree.refuse(&["notes/old.txt"]);
    row_a_segment(&kit)?;
    assert_eq!((lacking(&kit), kit.found("granite")?), (false, vec!["kit/notes/old.txt:1-1".to_owned()]));
    Ok(())
}

#[test]
fn a_document_whose_pages_were_lost_and_that_cannot_be_read_leaves_the_mark_for_the_next_sync() -> Tested {
    for waiting in [&[1, 2][..], &[]] {
        let (fake, kit) = rig()?;
        pack(&fake, &kit, vec![scan(outer("slate cover"), 3, waiting)]);
        kit.sync()?;
        let layer = kit.collection.snapshot().manifest().pages.first().copied().ok_or("a layer")?;
        kit.files.remove(&kit.collection.folder().join(pages_name(layer.id)))?;
        let again = reopened(&kit, &kit.files)?;
        again.tree.refuse(&["pack.aa"]);
        again.sync()?;
        assert_eq!((lacking(&again), again.found("slate")?.len()), (true, 1), "{waiting:?}");
        again.tree.refuse(&[]);
        again.sync()?;
        let waits = again.collection.snapshot().manifest().totals.waiting.pages;
        assert_eq!((lacking(&again), waits), (false, wide(waiting.len())));
        assert_pages_add_up(&again, "healed")?;
    }
    Ok(())
}

#[test]
fn a_lost_document_inside_a_file_that_cannot_be_read_just_now_leaves_the_mark_until_it_can() -> Tested {
    let (fake, kit) = rig()?;
    let parts = |first| vec![outer("granite outer"), first, inner("two.md", "slate second")];
    pack(&fake, &kit, parts(inner("one.md", "basalt first")));
    row_a_segment(&kit)?;
    lose(&kit, "pack.aa#one.md")?;
    let unread = Readout { body: Body::Unread("cannot be read just now".to_owned()), ..inner("one.md", "") };
    nest(&fake, "pack.aa", parts(unread));
    row_a_segment(&kit)?;
    assert_eq!((lacking(&kit), kit.found("slate")?.len(), kit.found("basalt")?.len()), (true, 1, 0));
    nest(&fake, "pack.aa", parts(inner("one.md", "basalt first")));
    row_a_segment(&kit)?;
    assert_eq!((lacking(&kit), kit.found("slate")?.len(), kit.found("basalt")?.len()), (false, 1, 1));
    Ok(())
}

#[test]
fn a_store_that_lost_its_manifest_loses_nothing_to_a_sync_that_could_read_nothing() -> Tested {
    for (unread, ended) in [(&[""][..], false), (&["notes/old.txt", "new.txt"], true)] {
        let kit = Kit::new()?;
        kit.tree.put("notes/old.txt", "an old granite note");
        kit.tree.put("new.txt", "a new basalt note");
        row_a_segment(&kit)?;
        let manifest = kit.collection.folder().join(name(kit.collection.snapshot().manifest().number));
        kit.files.faults.damage(&manifest, 30);
        let again = reopened(&kit, &kit.files)?;
        assert_eq!((lacking(&again), again.collection.snapshot().parts().len()), (true, 0));
        let files = kit.files.faults.paths();
        again.tree.refuse(unread);
        assert_eq!((row_a_segment(&again).is_ok(), lacking(&again)), (ended, true));
        assert_eq!(kit.files.faults.paths(), files);
        drop(again);
        kit.files.faults.damage(&manifest, 30);
        let whole = reopened(&kit, &kit.files)?;
        assert_eq!((lacking(&whole), whole.found("granite")?.len(), whole.found("basalt")?.len()), (false, 1, 1));
        kit.tree.refuse(&[]);
    }
    Ok(())
}
