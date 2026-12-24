use std::sync::Arc;

use sift_convert::ConvertFault;
use sift_core::hash::ContentHash;
use sift_core::page::PageEnd;
use sift_store::files::Files;
use sift_store::manifest::pages_name;
use sift_store::records::{PageOutcome, PageRecord, ReadBy};
use sift_sync::PagesReport;
use sift_testkit::converter::{change, nest, pass, stop_on};
use sift_testkit::drawer::{DrawLot, late};
use sift_testkit::pages::{PageRows, page_read};

use crate::nested::{Tested, inner, outer, refused};
use crate::paged::{add_layer, assert_pages_add_up, row, scan};
use crate::reading_rig::{ReadingRig, pages_of, reading_rig, texts_of};
use crate::unread_healing::give_up;

const CONTROL: &str = "control.bmp";

fn rig(files: &[(&str, u32)]) -> Tested<ReadingRig> {
    let rig = reading_rig(1)?;
    files.iter().try_for_each(|(name, pages)| rig.scanned(name, *pages))?;
    rig.kit.sync()?;
    Ok(rig)
}

fn ended() -> ConvertFault {
    ConvertFault::Ended("the convert worker ended: no memory is left".to_owned())
}

#[test]
fn a_drawer_that_ends_on_its_own_picture_too_stops_the_reading_and_blames_no_page() -> Tested {
    for fault in [ended(), late()] {
        let rig = rig(&[("a.aa", 3), ("b.aa", 2)])?;
        for (name, page) in [("a.aa", 1), ("b.aa", 1), (CONTROL, 1)] {
            rig.drawer.page(name, page, DrawLot::Stops(fault.clone()));
        }
        let told = Some(format!("no page is drawn: {fault}"));
        assert_eq!(rig.read()?, PagesReport { ended: told, ..PagesReport::default() });
        assert_eq!((rig.waiting(), rig.texts("a.aa")?), (5, Vec::new()));
    }
    Ok(())
}

#[test]
fn a_drawer_that_draws_nothing_for_its_own_picture_blames_no_page_either() -> Tested {
    let rig = rig(&[("a.aa", 2)])?;
    rig.drawer.page("a.aa", 1, DrawLot::Stops(ended()));
    rig.drawer.page(CONTROL, 1, DrawLot::Undrawn("the library is gone".to_owned()));
    assert_eq!(rig.read()?.ended.as_deref(), Some("no page is drawn: the library is gone"));
    assert_eq!(rig.waiting(), 2);
    Ok(())
}

#[test]
fn a_file_that_could_not_be_read_just_now_keeps_its_pages_waiting_and_is_read_from_another() -> Tested {
    let denied = "cannot be read: access is denied";
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.kit.sync()?;
    rig.drawer.page("a.aa", 1, DrawLot::Stops(ConvertFault::Changed(denied.to_owned())));
    let left = Some(format!("`a.aa` {denied}"));
    assert_eq!(rig.read()?, PagesReport { left, ..PagesReport::default() });
    assert_eq!(rig.waiting(), 2);
    nest(&rig.converter, "z.aa", vec![scan(outer("cover of a.aa"), 2, &[1, 2])]);
    rig.kit.tree.put("z.aa", "the bytes of a.aa");
    rig.readable("z.aa", 2)?;
    rig.kit.sync()?;
    assert_eq!((rig.read()?.read, rig.asked()), (2, pages_of("z.aa", 1..=2)));
    Ok(())
}

#[test]
fn a_file_that_changed_before_the_worker_refused_it_costs_no_page() -> Tested {
    let rig = rig(&[("a.aa", 2)])?;
    let tree = Arc::clone(&rig.kit.tree);
    rig.drawer.at_page("a.aa", 1, Box::new(move || tree.put("a.aa", "other bytes, half written")));
    rig.drawer.page("a.aa", 1, DrawLot::Stops(ConvertFault::Refused("is no PDF".to_owned())));
    let left = Some("`a.aa` changed while it was read: sync again".to_owned());
    assert_eq!(rig.read()?, PagesReport { left, ..PagesReport::default() });
    assert_eq!(rig.waiting(), 2);
    Ok(())
}

#[test]
fn a_file_that_every_sync_reads_anew_says_so_and_keeps_its_pages_waiting() -> Tested {
    let rig = reading_rig(1)?;
    rig.kit.tree.put("pack.aa#one.md", "a file of that very name");
    let held = vec![scan(outer("a cover"), 1, &[1]), inner("one.md", "marl")];
    nest(&rig.converter, "pack.aa", held);
    rig.kit.tree.put("pack.aa", "the bytes of the pack");
    rig.readable("pack.aa", 1)?;
    assert_eq!(rig.kit.sync()?.failures, 1);
    let why = "is not read to its end, or holds something that could not be read: its pages wait for a sync that does";
    assert_eq!(rig.read()?, PagesReport { left: Some(format!("`pack.aa` {why}")), ..PagesReport::default() });
    Ok(())
}

fn refused_by(rig: &ReadingRig, path: &str, page: u32, model: &str) -> Tested {
    let (document, mut rows) = (row(&rig.kit, path)?, PageRows::default());
    let read = page_read(document.content, page, PageEnd::Whole);
    let by = ReadBy { model: ContentHash::of(model.as_bytes()), ..read.by };
    let record = PageRecord { by, outcome: PageOutcome::Refused { reason: "is too faint".to_owned() }, ..read };
    rows.note(document.advanced(std::slice::from_ref(&record)));
    rows.keep(record, b"");
    add_layer(&rig.kit, &rows)
}

#[test]
fn a_page_that_an_earlier_model_refused_is_asked_again_with_the_ones_that_wait() -> Tested {
    let rig = rig(&[("a.aa", 4)])?;
    refused_by(&rig, "a.aa", 2, "an earlier model")?;
    assert_eq!(row(&rig.kit, "a.aa")?.refused, 1);
    rig.read()?;
    assert_eq!((rig.asked(), rig.texts("a.aa")?), (pages_of("a.aa", 1..=4), texts_of("a.aa", 1..=4)));
    assert_eq!(rig.drawer.calls().into_iter().map(|call| call.pages).collect::<Vec<_>>(), [[1, 2, 3, 4]]);
    Ok(())
}

#[test]
fn a_file_read_again_only_for_its_pages_keeps_its_documents_when_the_worker_ends_or_is_late() -> Tested {
    for fault in [late(), ended()] {
        let rig = rig(&[("a.aa", 2)])?;
        rig.read()?;
        stop_on(&rig.converter, "a.aa", fault);
        let report = rig.kit.sync()?;
        assert_eq!((report.failures, rig.kit.found("cover")?.len()), (1, 1));
        pass(&rig.converter, "a.aa");
        rig.kit.sync()?;
        assert_eq!((rig.kit.found("text")?.len(), row(&rig.kit, "a.aa")?.placed), (1, 2));
    }
    Ok(())
}

#[test]
fn a_file_read_again_for_its_pages_that_a_newer_reader_refuses_is_refused_once() -> Tested {
    let rig = rig(&[("a.aa", 2)])?;
    rig.read()?;
    change(&rig.converter, "aa", 2);
    stop_on(&rig.converter, "a.aa", ConvertFault::Refused("is no scan".to_owned()));
    assert_eq!((rig.kit.sync()?.failures, rig.kit.found("cover")?.len()), (1, 0));
    let calls = rig.converter.calls().len();
    assert_eq!((rig.kit.sync()?.failures, rig.converter.calls().len()), (1, calls));
    Ok(())
}

#[test]
fn equal_files_read_again_for_their_pages_all_keep_their_documents() -> Tested {
    let rig = reading_rig(1)?;
    for name in ["a.aa", "b.aa"] {
        rig.scanned(name, 2)?;
        rig.kit.tree.put(name, "the bytes of both");
    }
    rig.converter.supporting("aa", "alpha", 1);
    rig.kit.sync()?;
    assert_eq!(rig.read()?.read, 2);
    for name in ["a.aa", "b.aa"] {
        stop_on(&rig.converter, name, late());
    }
    assert_eq!(rig.kit.sync()?.failures, 2);
    for name in ["a.aa", "b.aa"] {
        assert_eq!(row(&rig.kit, name)?.read, 2, "{name}");
    }
    Ok(())
}

#[test]
fn a_file_inside_another_that_is_late_when_its_pages_are_placed_keeps_its_document() -> Tested {
    let rig = reading_rig(1)?;
    nest(&rig.converter, "pack.aa", vec![outer("a list"), scan(inner("b.aa", "a cover"), 2, &[1, 2])]);
    rig.kit.tree.put("pack.aa", "the bytes of the pack");
    rig.readable("pack.aa#b.aa", 2)?;
    rig.kit.sync()?;
    rig.read()?;
    assert_eq!(row(&rig.kit, "pack.aa#b.aa")?.read, 2);
    stop_on(&rig.converter, "b.aa", late());
    for _ in 0..2 {
        assert_eq!((rig.kit.sync()?.failures, rig.kit.found("cover")?.len()), (1, 1));
    }
    pass(&rig.converter, "b.aa");
    assert_eq!(rig.kit.sync()?.failures, 0);
    assert_eq!(row(&rig.kit, "pack.aa#b.aa")?.placed, 2);
    Ok(())
}

#[test]
fn a_file_inside_another_that_a_newer_reader_refuses_goes_while_one_that_is_late_stays() -> Tested {
    let rig = reading_rig(1)?;
    let late_one = || scan(inner("b.aa", "a cover"), 2, &[1, 2]);
    nest(&rig.converter, "pack.aa", vec![outer("a list"), late_one(), inner("c.aa", "marble")]);
    rig.kit.tree.put("pack.aa", "the bytes of the pack");
    rig.readable("pack.aa#b.aa", 2)?;
    rig.kit.sync()?;
    rig.read()?;
    change(&rig.converter, "aa", 2);
    nest(&rig.converter, "pack.aa", vec![outer("a list"), late_one(), refused("c.aa", "is no letter")]);
    stop_on(&rig.converter, "b.aa", late());
    assert_eq!(rig.kit.sync()?.failures, 2);
    assert_eq!((rig.kit.found("cover")?.len(), rig.kit.found("marble")?.len()), (1, 0));
    Ok(())
}

#[test]
fn a_pdf_is_proven_by_a_pdf_and_a_picture_by_a_picture() -> Tested {
    let rig = reading_rig(1)?;
    for (extension, name) in [("pdf", "papers"), ("png", "pictures")] {
        rig.converter.supporting(extension, name, 1);
    }
    for name in ["a.pdf", "b.png"] {
        rig.scanned(name, 1)?;
        rig.drawer.page(name, 1, DrawLot::Stops(ended()));
    }
    nest(&rig.converter, "pack.aa", vec![outer("a list"), scan(inner("c.pdf", "a cover"), 1, &[1])]);
    rig.kit.tree.put("pack.aa", "the bytes of the pack");
    rig.drawer.page("pack.aa#c.pdf", 1, DrawLot::Stops(ended()));
    rig.kit.sync()?;
    assert_eq!(rig.read()?.refused, 3);
    let mut controls: Vec<String> = rig.drawer.calls().into_iter().map(|call| call.name).collect();
    controls.retain(|name| name.starts_with("control"));
    controls.sort_unstable();
    assert_eq!(controls, ["control.bmp", "control.pdf", "control.pdf"]);
    Ok(())
}

#[test]
fn a_file_that_changed_after_its_pages_were_read_and_is_refused_now_leaves_the_store() -> Tested {
    let rig = rig(&[("a.aa", 2)])?;
    rig.read()?;
    rig.kit.tree.put("a.aa", "other bytes, longer than the ones before");
    stop_on(&rig.converter, "a.aa", ConvertFault::Refused("is no scan".to_owned()));
    assert_eq!((rig.kit.sync()?.failures, rig.kit.found("cover")?.len()), (1, 0));
    Ok(())
}

#[test]
fn a_reading_that_meets_a_damaged_file_of_pages_counts_what_is_left() -> Tested {
    let rig = rig(&[("a.aa", 2)])?;
    for (name, pages) in [("b.aa", 3), ("c.aa", 4)] {
        rig.scanned(name, pages)?;
        rig.kit.sync()?;
    }
    rig.drawer.page("c.aa", 1, DrawLot::Stops(ConvertFault::Changed("cannot be read".to_owned())));
    let first = rig.kit.collection.snapshot().manifest().pages.first().copied().ok_or("a layer")?;
    rig.kit.files.faults.damage(&rig.kit.collection.folder().join(pages_name(first.id)), 30);
    assert_eq!(rig.read()?.read, 3);
    let snapshot = rig.kit.collection.snapshot();
    assert_eq!((snapshot.manifest().lacking, rig.waiting(), snapshot.manifest().totals.read), (true, 4, 3));
    Ok(())
}

#[test]
fn while_a_store_is_not_healed_its_pages_are_counted_from_what_is_left() -> Tested {
    let rig = rig(&[("a.aa", 2)])?;
    for (name, pages) in [("b.aa", 3), ("c.aa", 4)] {
        rig.scanned(name, pages)?;
        rig.kit.sync()?;
    }
    let first = rig.kit.collection.snapshot().manifest().pages.first().copied().ok_or("a layer")?;
    rig.kit.files.remove(&rig.kit.collection.folder().join(pages_name(first.id)))?;
    let files = Arc::clone(&rig.kit.files);
    let rig = rig.reopened(&files)?;
    rig.kit.tree.refuse(&["a.aa"]);
    rig.kit.tree.put("note.md", "a note that has the sync publish");
    rig.kit.sync()?;
    assert_eq!((rig.kit.collection.snapshot().manifest().lacking, rig.waiting()), (true, 7));
    rig.read()?;
    assert_eq!((rig.kit.collection.snapshot().manifest().lacking, rig.waiting()), (true, 0));
    rig.kit.tree.refuse(&[]);
    rig.kit.sync()?;
    assert_eq!((rig.kit.collection.snapshot().manifest().lacking, rig.waiting()), (false, 2));
    assert_pages_add_up(&rig.kit, "healed")
}

#[test]
fn a_record_of_a_page_that_is_asked_for_no_more_does_not_keep_a_store_from_healing() -> Tested {
    let rig = rig(&[("a.aa", 2)])?;
    let mut rows = PageRows::default();
    rows.keep(page_read(row(&rig.kit, "a.aa")?.content, 9, PageEnd::Whole), b"");
    add_layer(&rig.kit, &rows)?;
    rig.kit.tree.put("note.md", "granite");
    rig.kit.sync()?;
    let last = rig.kit.collection.snapshot().manifest().segments.len().checked_sub(1).ok_or("a segment")?;
    give_up(&rig.kit, last)?;
    rig.kit.tree.refuse(&["a.aa"]);
    rig.kit.sync()?;
    assert_eq!((rig.kit.collection.snapshot().manifest().lacking, rig.kit.found("granite")?.len()), (false, 1));
    Ok(())
}
