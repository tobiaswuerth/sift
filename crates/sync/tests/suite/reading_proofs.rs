use sift_convert::ConvertFault;
use sift_store::files::Files;
use sift_store::manifest::pages_name;
use sift_sync::ReadingTold;
use sift_testkit::converter::{change, lay, nest, pass, stop_on};
use sift_testkit::drawer::{DrawLot, late};
use sift_testkit::reader::{PageLot, whole};

use crate::nested::{Tested, inner, outer, refused};
use crate::paged::{assert_pages_add_up, scan};
use crate::reading_rig::{
    ReadingRig, all, asked, back, failed, held, named, pages_of, reading_rig, refusals, restarted, sorted, sum, text,
    texts, texts_of,
};

const CONTROL: &str = "control.bmp";

fn rig(files: &[(&str, u32)]) -> Tested<ReadingRig> {
    let rig = reading_rig(1)?;
    files.iter().try_for_each(|(name, pages)| rig.scanned(name, *pages))?;
    Ok(rig)
}

fn worker_ended() -> ConvertFault {
    ConvertFault::Ended("the convert worker ended: no memory is left".to_owned())
}

fn lacking(rig: &ReadingRig) -> bool {
    rig.kit.collection.snapshot().manifest().lacking
}

#[test]
fn a_drawer_that_ends_on_its_own_picture_too_stops_the_reading_and_blames_no_page() -> Tested {
    for fault in [worker_ended(), late()] {
        let rig = rig(&[("a.aa", 3), ("b.aa", 2)])?;
        for (name, page) in [("a.aa", 1), ("b.aa", 1), (CONTROL, 1)] {
            rig.drawer.page(name, page, DrawLot::Stops(fault.clone()));
        }
        let report = rig.read()?;
        let why = format!("no page is drawn: {fault}");
        assert_eq!(
            report.reading,
            ReadingTold { held: back(2, 5), ended: Some(failed(&why)), ..ReadingTold::default() }
        );
        assert_eq!(
            (report.failures, held(&rig)?, rig.kit.found("cover")?.len()),
            (0, named(&["a.aa", "b.aa"]).named.into_iter().collect(), 0)
        );
    }
    Ok(())
}

#[test]
fn a_drawer_that_draws_nothing_for_its_own_picture_blames_no_page_either() -> Tested {
    let rig = rig(&[("a.aa", 2)])?;
    rig.drawer.page("a.aa", 1, DrawLot::Stops(worker_ended()));
    rig.drawer.page(CONTROL, 1, DrawLot::Undrawn("the library is gone".to_owned()));
    let report = rig.read()?;
    assert_eq!(report.reading.ended, Some(failed("no page is drawn: the library is gone")));
    assert_eq!((report.reading.entered, report.reading.held, report.failures), (all(0), back(1, 2), 0));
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
        rig.drawer.page(name, 1, DrawLot::Stops(worker_ended()));
    }
    nest(&rig.converter, "pack.bb", vec![outer("a list"), scan(inner("c.pdf", "a cover"), 1, &[1])]);
    rig.kit.tree.put("pack.bb", "the bytes of the pack");
    rig.drawer.page("pack.bb#c.pdf", 1, DrawLot::Stops(worker_ended()));
    assert_eq!(rig.read()?.reading.entered.refused, 3);
    let mut controls: Vec<String> = rig.drawer.calls().into_iter().map(|call| call.name).collect();
    controls.retain(|name| name.starts_with("control"));
    assert_eq!(sorted(controls), ["control.bmp", "control.pdf", "control.pdf"]);
    Ok(())
}

#[test]
fn a_file_read_again_only_for_its_pages_keeps_its_document_when_the_worker_ends_or_is_late() -> Tested {
    for fault in [late(), worker_ended()] {
        let rig = rig(&[("a.aa", 2)])?;
        rig.kit.sync()?;
        stop_on(&rig.converter, "a.aa", fault);
        assert_eq!((rig.read()?.failures, rig.kit.found("cover")?.len()), (1, 1));
        pass(&rig.converter, "a.aa");
        assert_eq!((rig.read()?.failures, texts(&rig, "a.aa")?), (0, texts_of("a.aa", 1..=2)));
    }
    Ok(())
}

#[test]
fn a_file_read_again_for_its_pages_that_a_newer_reader_refuses_is_refused_once() -> Tested {
    let rig = rig(&[("a.aa", 2)])?;
    rig.kit.sync()?;
    change(&rig.converter, "aa", 2);
    stop_on(&rig.converter, "a.aa", ConvertFault::Refused("is no scan".to_owned()));
    assert_eq!((rig.read()?.failures, rig.kit.found("cover")?.len()), (1, 0));
    let calls = rig.converter.calls().len();
    assert_eq!((rig.read()?.failures, rig.converter.calls().len()), (1, calls));
    Ok(())
}

#[test]
fn equal_files_read_again_for_their_pages_all_keep_their_documents() -> Tested {
    let rig = rig(&[("a.aa", 2), ("b.aa", 2)])?;
    for name in ["a.aa", "b.aa"] {
        rig.kit.tree.put(name, "the bytes of both");
    }
    rig.kit.sync()?;
    for name in ["a.aa", "b.aa"] {
        stop_on(&rig.converter, name, late());
    }
    assert_eq!(rig.read()?.failures, 2);
    let shown = [text(&rig, "a.aa")?, text(&rig, "b.aa")?];
    assert_eq!((shown.iter().all(|shown| shown.starts_with("cover of ")), shown[0] == shown[1]), (true, true));
    Ok(())
}

#[test]
fn a_file_inside_another_that_is_late_when_it_is_read_again_keeps_its_document() -> Tested {
    let rig = reading_rig(1)?;
    nest(&rig.converter, "pack.bb", vec![outer("a list"), scan(inner("b.aa", "a cover"), 2, &[1, 2])]);
    rig.kit.tree.put("pack.bb", "the bytes of the pack");
    rig.readable("pack.bb#b.aa", 2)?;
    rig.kit.sync()?;
    stop_on(&rig.converter, "b.aa", late());
    for _ in 0..2 {
        assert_eq!((rig.read()?.failures, rig.kit.found("cover")?.len()), (1, 1));
    }
    pass(&rig.converter, "b.aa");
    assert_eq!((rig.read()?.failures, texts(&rig, "pack.bb#b.aa")?), (0, texts_of("pack.bb#b.aa", 1..=2)));
    Ok(())
}

#[test]
fn a_file_inside_another_that_a_newer_reader_refuses_goes_while_one_that_is_late_stays() -> Tested {
    let rig = reading_rig(1)?;
    let late_one = || scan(inner("b.aa", "a cover"), 2, &[1, 2]);
    nest(&rig.converter, "pack.bb", vec![outer("a list"), late_one(), inner("c.aa", "marble")]);
    rig.kit.tree.put("pack.bb", "the bytes of the pack");
    rig.readable("pack.bb#b.aa", 2)?;
    rig.kit.sync()?;
    change(&rig.converter, "bb", 2);
    nest(&rig.converter, "pack.bb", vec![outer("a list"), late_one(), refused("c.aa", "is no letter")]);
    stop_on(&rig.converter, "b.aa", late());
    assert_eq!(rig.read()?.failures, 2);
    assert_eq!((rig.kit.found("cover")?.len(), rig.kit.found("marble")?.len()), (1, 0));
    Ok(())
}

#[test]
fn a_damaged_file_of_pages_costs_a_second_reading_and_never_a_sync() -> Tested {
    let mut read_again = 0;
    for place in (0..720).step_by(24) {
        let rig = rig(&[("a.aa", 2)])?;
        rig.lot("a.aa", 2, PageLot::Read(whole("the estuary at dusk")))?;
        rig.read()?;
        for layer in rig.kit.collection.snapshot().manifest().pages.clone() {
            rig.kit.files.faults.damage(&rig.kit.collection.folder().join(pages_name(layer.id)), place);
        }
        let rig = restarted(rig)?;
        rig.scanned("b.aa", 2)?;
        for number in [1, 2] {
            rig.drawer.page("b.aa", number, DrawLot::Like { file: "a.aa".to_owned(), number });
        }
        rig.read().map_err(|failure| format!("{place}: {failure}"))?;
        rig.read().map_err(|failure| format!("{place}, again: {failure}"))?;
        let expected = vec!["a.aa text 1".to_owned(), "the estuary at dusk".to_owned()];
        assert_eq!((texts(&rig, "a.aa")?, texts(&rig, "b.aa")?), (expected.clone(), expected), "{place}");
        assert_eq!((held(&rig)?, lacking(&rig)), (Vec::new(), false), "{place}");
        read_again += usize::from(asked(&rig).len() > 2);
    }
    assert!(read_again > 0, "no damage cost a reading");
    Ok(())
}

#[test]
fn a_store_that_lost_what_was_read_is_mended_once_the_document_is_held_again() -> Tested {
    let rig = rig(&[("a.aa", 2), ("b.aa", 1)])?;
    rig.read()?;
    for layer in rig.kit.collection.snapshot().manifest().pages.clone() {
        rig.kit.files.remove(&rig.kit.collection.folder().join(pages_name(layer.id)))?;
    }
    let rig = restarted(rig)?;
    assert!(lacking(&rig));
    let gone = sift_encode::WorkerFault::Unreachable("is gone".to_owned());
    rig.line.outliner.turn_away(gone, usize::MAX, |_| true);
    let told = rig.read()?.reading;
    assert_eq!((told.held, lacking(&rig)), (back(2, 3), false));
    assert_eq!((texts(&rig, "a.aa")?, texts(&rig, "b.aa")?), (texts_of("a.aa", 1..=2), texts_of("b.aa", [1])));
    rig.line.outliner.reach();
    assert_eq!((rig.read()?.reading.entered, held(&rig)?), (all(3), Vec::new()));
    assert_pages_add_up(&rig.kit, "mended")
}

#[test]
fn a_store_is_mended_once_a_scan_whose_pages_it_lost_is_held_again_though_it_cannot_be_drawn_yet() -> Tested {
    let rig = rig(&[("a.aa", 2)])?;
    rig.read()?;
    for layer in rig.kit.collection.snapshot().manifest().pages.clone() {
        rig.kit.files.remove(&rig.kit.collection.folder().join(pages_name(layer.id)))?;
    }
    let rig = restarted(rig)?;
    rig.drawer.close(ConvertFault::Unreachable("sift-convert was not found".to_owned()));
    assert_eq!((rig.read()?.failures, lacking(&rig), rig.kit.found("cover")?.len()), (0, false, 1));
    sift_testkit::drawer::reopen(&rig.drawer);
    assert_eq!((rig.read()?.reading.entered, lacking(&rig)), (all(2), false));
    assert_eq!(asked(&rig), [pages_of("a.aa", 1..=2), pages_of("a.aa", 1..=2)].concat());
    Ok(())
}

#[test]
fn a_file_that_is_refused_after_it_was_held_is_held_no_more() -> Tested {
    let rig = rig(&[("a.aa", 2)])?;
    let gone = sift_encode::WorkerFault::Unreachable("is gone".to_owned());
    rig.line.outliner.turn_away(gone, 1, |_| true);
    assert_eq!((rig.read()?.reading.held, held(&rig)?), (back(1, 2), vec!["a.aa".to_owned()]));
    rig.kit.tree.put("a.aa", "other bytes, longer than the ones before");
    stop_on(&rig.converter, "a.aa", ConvertFault::Refused("is no scan".to_owned()));
    assert_eq!((rig.read()?.failures, held(&rig)?), (1, Vec::new()));
    Ok(())
}

#[test]
fn a_held_file_that_changed_into_one_without_pages_enters_at_once() -> Tested {
    let rig = rig(&[("a.aa", 2)])?;
    let gone = sift_encode::WorkerFault::Unreachable("is gone".to_owned());
    rig.line.outliner.turn_away(gone, 1, |_| true);
    rig.read()?;
    lay(&rig.converter, "a.aa", vec![outer("a page of words")]);
    rig.kit.tree.put("a.aa", "other bytes, of another length");
    assert_eq!(rig.read()?.reading, ReadingTold::default());
    assert_eq!((text(&rig, "a.aa")?.as_str(), held(&rig)?), ("a page of words", Vec::new()));
    assert_eq!(refusals(&rig, "a.aa")?, Vec::<String>::new());
    Ok(())
}

fn left_held(rig: &ReadingRig) -> Tested {
    let gone = sift_encode::WorkerFault::Unreachable("is gone".to_owned());
    rig.line.outliner.turn_away(gone, 1, |_| true);
    assert_ne!(rig.read()?.reading.held.documents, 0);
    Ok(())
}

#[test]
fn a_held_file_whose_worker_cannot_be_reached_stays_held_and_so_do_the_documents_it_holds() -> Tested {
    let rig = rig(&[("a.aa", 2)])?;
    nest(&rig.converter, "pack.bb", vec![scan(outer("a list"), 1, &[1]), scan(inner("one.md", "basalt"), 1, &[1])]);
    rig.kit.tree.put("pack.bb", "the bytes of the pack");
    rig.readable("pack.bb", 1)?;
    rig.readable("pack.bb#one.md", 1)?;
    left_held(&rig)?;
    let every = ["a.aa", "pack.bb", "pack.bb#one.md"];
    assert_eq!(held(&rig)?, every);
    rig.kit.tree.put("a.aa", "other bytes of a.aa");
    for name in ["a.aa", "pack.bb"] {
        stop_on(&rig.converter, name, ConvertFault::Unreachable("the worker could not be reached".to_owned()));
    }
    assert_eq!((rig.read()?.failures, held(&rig)?), (2, every.map(str::to_owned).to_vec()));
    for name in ["a.aa", "pack.bb"] {
        pass(&rig.converter, name);
    }
    assert_eq!((rig.read()?.failures, held(&rig)?), (0, Vec::new()));
    assert_eq!((texts(&rig, "a.aa")?, texts(&rig, "pack.bb#one.md")?.len()), (texts_of("a.aa", 1..=2), 1));
    Ok(())
}

#[test]
fn a_held_scan_enters_with_the_text_it_has_when_a_sync_has_no_reading_model() -> Tested {
    let rig = rig(&[("a.aa", 2)])?;
    left_held(&rig)?;
    rig.kit.sync()?;
    assert_eq!((held(&rig)?, text(&rig, "a.aa")?.as_str()), (Vec::new(), "cover of a.aa"));
    assert_eq!(rig.kit.collection.snapshot().manifest().totals.owed, sum(1, 2));
    assert_eq!((rig.read()?.reading.entered, texts(&rig, "a.aa")?), (all(2), texts_of("a.aa", 1..=2)));
    assert_pages_add_up(&rig.kit, "read at last")
}
