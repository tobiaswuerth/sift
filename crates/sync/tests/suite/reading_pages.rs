use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::page::PageEnd;
use sift_proto::reading::{PageText, SCAN_LONGEST};
use sift_store::totals::{PageSum, PageTotals};
use sift_sync::PagesReport;
use sift_testkit::converter::nest;
use sift_testkit::drawer::DrawLot;
use sift_testkit::memory::Memory;
use sift_testkit::reader::PageLot;

use crate::nested::{Tested, inner, outer};
use crate::paged::{assert_pages_add_up, scan};
use crate::reading_rig::{pages_of, reading_rig, texts_of};

fn read(pages: u64) -> PagesReport {
    PagesReport { read: pages, ..PagesReport::default() }
}

fn like(file: &str, number: u32) -> DrawLot {
    DrawLot::Like { file: file.to_owned(), number }
}

fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort_unstable();
    names
}

#[test]
fn a_folder_of_scans_is_read_with_one_call_for_each_picture_and_then_nothing_waits() -> Tested {
    let mut rig = reading_rig(4)?;
    rig.side_by_side = 3;
    let files = [("a.aa", 1), ("b.aa", 7), ("c.aa", 8), ("deep/d.aa", 9), ("deep/e.aa", 30)];
    for (name, pages) in files {
        rig.scanned(name, pages)?;
    }
    rig.kit.tree.put("plain.md", "a note without pages");
    let report = rig.kit.sync()?;
    assert_eq!(
        (report.failed, rig.kit.collection.snapshot().manifest().totals.waiting),
        (Vec::new(), PageSum { documents: 5, pages: 55 })
    );
    assert_eq!(rig.read()?, read(55));
    let every = files.iter().flat_map(|(name, pages)| pages_of(name, 1..=*pages)).collect();
    assert_eq!(sorted(rig.asked()), sorted(every));
    for (name, pages) in files {
        assert_eq!(rig.texts(name)?, texts_of(name, 1..=pages), "{name}");
    }
    let PageTotals { waiting, read: done, .. } = rig.kit.collection.snapshot().manifest().totals;
    assert_eq!((waiting, done), (PageSum::default(), 55));
    assert_pages_add_up(&rig.kit, "after the reading")?;
    let started = rig.line.started();
    assert_eq!((rig.read()?, rig.line.started()), (PagesReport::default(), started));
    assert_eq!(rig.asked().len(), 55);
    Ok(())
}

#[test]
fn nothing_that_waits_asks_for_no_model_and_opens_no_drawer() -> Tested {
    let rig = reading_rig(1)?;
    rig.kit.tree.put("plain.md", "a note without pages");
    rig.kit.sync()?;
    assert_eq!(rig.read()?, PagesReport::default());
    assert_eq!((rig.line.started(), rig.drawer.opened()), (0, 0));
    Ok(())
}

#[test]
fn the_shortest_documents_are_read_first_in_windows_of_eight_pages_at_the_side_the_model_asks_for() -> Tested {
    let rig = reading_rig(1)?;
    for (name, pages) in [("long.aa", 19), ("short.aa", 2), ("middle.aa", 8)] {
        rig.scanned(name, pages)?;
    }
    rig.kit.sync()?;
    rig.read()?;
    let order = [pages_of("short.aa", 1..=2), pages_of("middle.aa", 1..=8), pages_of("long.aa", 1..=19)].concat();
    assert_eq!(rig.asked(), order);
    let calls = rig.drawer.calls();
    let asked: Vec<(&str, usize)> = calls.iter().map(|call| (call.name.as_str(), call.pages.len())).collect();
    assert_eq!(asked, [("short.aa", 2), ("middle.aa", 8), ("long.aa", 8), ("long.aa", 8), ("long.aa", 3)]);
    assert_eq!(calls.iter().map(|call| call.longest).collect::<Vec<u16>>(), [SCAN_LONGEST; 5]);
    assert_eq!((rig.drawer.opened(), rig.line.started()), (1, 1));
    Ok(())
}

#[test]
fn a_scan_inside_another_file_is_read_by_its_name_in_that_file() -> Tested {
    let rig = reading_rig(2)?;
    let name = "box/50%: a #1.pdf";
    nest(&rig.converter, "mail.aa", vec![outer("a mail"), scan(inner(name, "a stamp"), 3, &[1, 3])]);
    rig.kit.tree.put("mail.aa", "the bytes of the mail");
    let address = "mail.aa#box/50%25%3A a %231.pdf";
    rig.readable(&format!("mail.aa#{name}"), 3)?;
    rig.kit.sync()?;
    assert_eq!(rig.read()?, read(2));
    assert_eq!(rig.texts(address)?, texts_of(&format!("mail.aa#{name}"), [1, 3]));
    Ok(())
}

#[test]
fn the_same_picture_is_read_once_whether_it_is_at_work_just_read_or_long_published() -> Tested {
    let rig = reading_rig(3)?;
    for (name, pages) in [("a.aa", 4), ("b.aa", 5)] {
        rig.scanned(name, pages)?;
    }
    for (name, number) in [("a.aa", 3), ("b.aa", 2), ("b.aa", 5)] {
        rig.drawer.page(name, number, like("a.aa", 1));
    }
    rig.kit.sync()?;
    assert_eq!(rig.read()?, read(9));
    let shown = [pages_of("a.aa", [1, 2, 4]), pages_of("b.aa", [1, 3, 4])].concat();
    assert_eq!(sorted(rig.asked()), sorted(shown.clone()));
    let own = |number: u32| format!("{number}: b.aa text {number}");
    let logo = |number: u32| format!("{number}: a.aa text 1");
    assert_eq!(rig.texts("b.aa")?, [own(1), logo(2), own(3), own(4), logo(5)]);
    rig.scanned("c.aa", 2)?;
    rig.drawer.page("c.aa", 1, like("a.aa", 1));
    rig.drawer.page("c.aa", 2, like("b.aa", 4));
    rig.kit.sync()?;
    assert_eq!(rig.read()?, read(2));
    assert_eq!(rig.asked().len(), shown.len());
    assert_eq!(rig.texts("c.aa")?, ["1: a.aa text 1", "2: b.aa text 4"]);
    Ok(())
}

#[test]
fn a_picture_of_another_shape_or_for_another_model_is_read_though_its_pixels_were_read_before() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.drawer.page("a.aa", 2, DrawLot::Narrow { file: "a.aa".to_owned(), number: 1 });
    rig.kit.sync()?;
    assert_eq!((rig.read()?, rig.asked()), (read(2), pages_of("a.aa", [1, 1])));
    rig.line.fake().become_model(ContentHash::of(b"another reading model"));
    rig.line.leave();
    rig.scanned("b.aa", 1)?;
    rig.drawer.page("b.aa", 1, like("a.aa", 1));
    rig.kit.sync()?;
    assert_eq!((rig.read()?, rig.asked()), (read(1), pages_of("a.aa", [1, 1, 1])));
    Ok(())
}

#[test]
fn a_page_of_one_colour_is_read_as_empty_without_the_model() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 3)?;
    rig.drawer.page("a.aa", 2, DrawLot::Blank);
    rig.kit.sync()?;
    assert_eq!(rig.read()?, read(3));
    assert_eq!(rig.asked(), pages_of("a.aa", [1, 3]));
    assert_eq!(rig.texts("a.aa")?, ["1: a.aa text 1", "2: ", "3: a.aa text 3"]);
    Ok(())
}

#[test]
fn a_page_that_ran_into_the_bound_or_a_loop_keeps_its_text_and_counts_as_read_in_part() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 3)?;
    for (number, end) in [(1, PageEnd::AtBound), (3, PageEnd::InLoop)] {
        rig.lot("a.aa", number, PageLot::Read(PageText { text: "marl ".repeat(40), end }))?;
    }
    rig.kit.sync()?;
    assert_eq!(rig.read()?, PagesReport { read: 1, cut: 2, ..PagesReport::default() });
    let part = "marl ".repeat(40);
    let expected = [format!("1 in part: {part}"), "2: a.aa text 2".to_owned(), format!("3 in part: {part}")];
    assert_eq!(rig.texts("a.aa")?, expected);
    assert_eq!(locked(&rig.heard).last().map(|heard| heard.read), Some(3));
    Ok(())
}

#[test]
fn what_was_read_is_there_after_the_store_is_opened_anew_and_the_hearer_was_told_of_it() -> Tested {
    let rig = reading_rig(2)?;
    rig.scanned("a.aa", 5)?;
    rig.kit.sync()?;
    rig.read()?;
    let last = locked(&rig.heard).last().copied().ok_or("something was heard")?;
    assert_eq!((last.read, last.at_work, last.tokens), (5, 0, 0));
    let files = Arc::<Memory>::clone(&rig.kit.files);
    let rig = rig.reopened(&files)?;
    assert_eq!(rig.texts("a.aa")?, texts_of("a.aa", 1..=5));
    assert_eq!(rig.read()?, PagesReport::default());
    Ok(())
}
