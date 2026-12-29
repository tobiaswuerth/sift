use std::path::PathBuf;
use std::sync::Arc;
use std::thread::scope;
use std::time::Duration;

use sift_core::held::locked;
use sift_store::failure::Failure;
use sift_store::totals::PageSum;
use sift_sync::WithoutRoom;
use sift_sync::source::{Extract, Listing, Source};
use sift_sync::{PagesEntered, Plan, ReadingTold, sync};
use sift_testkit::clock::until;
use sift_testkit::converter::{lay, nest};
use sift_testkit::drawer::DrawLot;
use sift_testkit::reader::PageLot;
use sift_testkit::tree::Tree;

use crate::nested::{Tested, inner, outer};
use crate::paged::{assert_pages_add_up, row, scan};
use crate::reading_rig::{
    ReadingRig, all, asked, back, begun, ended, failed, held, listed, pages_of, reading_rig, recalled, records,
    refusals, sorted, stored, sum, text, texts, texts_of,
};
use crate::recounted::{Told, told};
use crate::space::{space, spaced};
use crate::support::plan;

const PAGE_BYTES: u64 = 64;

fn taken(read: u64) -> ReadingTold {
    ReadingTold { entered: all(read), ..ReadingTold::default() }
}

fn assert_nowhere(rig: &ReadingRig, path: &str) -> Tested {
    let (snapshot, io) = (rig.kit.collection.snapshot(), rig.kit.collection.working());
    let held = snapshot.holds().get(io, path)?.ok_or("the document is held")?;
    assert_eq!(snapshot.catalog().get(io, path)?, None);
    assert_eq!(snapshot.places(io, &held.content)?.len(), 0);
    assert_eq!(rig.kit.found("cover")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_scan_is_in_no_segment_until_its_last_page_is_read_and_then_enters_whole_in_one_manifest() -> Tested {
    let rig = reading_rig(4)?;
    rig.scanned("a.aa", 3)?;
    rig.holding("a.aa", &[2])?;
    rig.kit.tree.put("plain.md", "a note about the ferry");
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| listed(&rig) == sum(1, 3) && asked(&rig).len() == 3 || reading.is_finished());
        until(|| !locked(&rig.words).is_empty() || reading.is_finished());
        assert_nowhere(&rig, "a.aa").map_err(|failure| failure.to_string())?;
        assert_eq!(rig.kit.found("ferry").map_err(|failure| failure.to_string())?, ["kit/plain.md:1-1"]);
        assert_eq!(locked(&rig.words).first().map(|words| words.added), Some(1));
        rig.line.let_go("a.aa", 2);
        ended(reading)
    })?;
    assert_eq!((told(&report), report.reading.clone()), (Told { added: 2, ..Told::default() }, taken(3)));
    assert_eq!((texts(&rig, "a.aa")?, held(&rig)?), (texts_of("a.aa", 1..=3), Vec::new()));
    assert_eq!((listed(&rig), row(&rig.kit, "a.aa")?.read), (PageSum::default(), 3));
    assert_eq!(rig.converter.calls().len(), 1, "a scan is converted once");
    assert_pages_add_up(&rig.kit, "after the reading")?;
    let number = rig.kit.collection.snapshot().manifest().number;
    let again = rig.read()?;
    assert_eq!((told(&again), again.reading), (Told { unchanged: 2, ..Told::default() }, ReadingTold::default()));
    assert_eq!((rig.converter.calls().len(), asked(&rig).len()), (1, 3));
    assert_eq!(rig.kit.collection.snapshot().manifest().number, number);
    Ok(())
}

#[test]
fn without_a_reading_model_nothing_is_held_and_a_later_sync_that_has_one_reads_the_pages() -> Tested {
    let rig = reading_rig(2)?;
    rig.scanned("a.aa", 2)?;
    rig.kit.sync()?;
    assert_eq!((held(&rig)?, text(&rig, "a.aa")?.as_str()), (Vec::new(), "cover of a.aa"));
    let totals = rig.kit.collection.snapshot().manifest().totals;
    assert_eq!((totals.textless, totals.owed), (sum(1, 2), sum(1, 2)));
    assert_eq!(rig.kit.sync()?.unchanged, 1);
    assert_eq!(rig.converter.calls().len(), 1);
    let report = rig.read()?;
    assert_eq!((report.reading, texts(&rig, "a.aa")?), (taken(2), texts_of("a.aa", 1..=2)));
    assert_eq!(rig.kit.collection.snapshot().manifest().totals.owed, PageSum::default());
    let again = (rig.kit.sync()?.unchanged, rig.read()?.unchanged);
    assert_eq!((again, rig.converter.calls().len(), asked(&rig).len()), ((1, 1), 2, 2));
    assert_pages_add_up(&rig.kit, "after the reading")
}

#[test]
fn the_older_version_of_a_changed_file_answers_until_the_new_one_is_whole() -> Tested {
    let rig = reading_rig(2)?;
    rig.scanned("a.aa", 1)?;
    rig.read()?;
    lay(&rig.converter, "a.aa", vec![scan(outer("the second cover"), 2, &[1, 2])]);
    rig.kit.tree.put("a.aa", "other bytes of a.aa");
    rig.drawer.page("a.aa", 2, DrawLot::Like { file: "b.aa".to_owned(), number: 2 });
    rig.holding("b.aa", &[2])?;
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| listed(&rig) == sum(1, 2) && asked(&rig).len() == 2 || reading.is_finished());
        let older = text(&rig, "a.aa").map_err(|failure| failure.to_string())?;
        assert_eq!(older, "cover of a.aa\n\n~ a.aa text 1");
        assert_eq!(rig.kit.found("second").map_err(|failure| failure.to_string())?, Vec::<String>::new());
        rig.line.let_go("b.aa", 2);
        ended(reading)
    })?;
    assert_eq!(told(&report), Told { changed: 1, ..Told::default() });
    assert_eq!(text(&rig, "a.aa")?, "the second cover\n\n~ a.aa text 1\n\n~ b.aa text 2");
    assert_eq!(asked(&rig).len(), 2, "the first page looks as before");
    assert_eq!(held(&rig)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_picture_is_asked_once_whichever_documents_show_it_and_never_by_a_later_sync() -> Tested {
    let rig = reading_rig(3)?;
    for (name, pages) in [("a.aa", 3), ("b.aa", 2)] {
        rig.scanned(name, pages)?;
    }
    rig.drawer.page("a.aa", 3, DrawLot::Like { file: "a.aa".to_owned(), number: 1 });
    rig.drawer.page("b.aa", 2, DrawLot::Like { file: "a.aa".to_owned(), number: 1 });
    assert_eq!(rig.read()?.reading, taken(5));
    let shown = [pages_of("a.aa", 1..=2), pages_of("b.aa", 1..=1)].concat();
    assert_eq!(sorted(asked(&rig)), shown);
    rig.scanned("c.aa", 1)?;
    rig.drawer.page("c.aa", 1, DrawLot::Like { file: "b.aa".to_owned(), number: 1 });
    assert_eq!(rig.read()?.reading, taken(1));
    assert_eq!((sorted(asked(&rig)), texts(&rig, "c.aa")?), (shown, texts_of("b.aa", 1..=1)));
    Ok(())
}

#[test]
fn two_files_of_the_same_bytes_are_both_held_and_enter_together() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 1)?;
    rig.holding("a.aa", &[1])?;
    lay(&rig.converter, "z.aa", vec![scan(outer("cover of a.aa"), 1, &[1])]);
    rig.kit.tree.put("z.aa", "the bytes of a.aa");
    rig.drawer.page("z.aa", 1, DrawLot::Like { file: "a.aa".to_owned(), number: 1 });
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| listed(&rig) == sum(2, 1) || reading.is_finished());
        assert_eq!(held(&rig).map_err(|failure| failure.to_string())?, ["a.aa", "z.aa"]);
        rig.line.let_go("a.aa", 1);
        ended(reading)
    })?;
    assert_eq!((told(&report).added, rig.converter.calls().len()), (2, 1));
    assert_eq!((texts(&rig, "a.aa")?, texts(&rig, "z.aa")?), (texts_of("a.aa", [1]), texts_of("a.aa", [1])));
    assert_eq!(held(&rig)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_document_without_space_to_be_held_is_left_unread_and_counted_until_there_is_space() -> Tested {
    let (mut rig, mut kit) = (reading_rig(2)?, spaced()?);
    kit.converter = rig.kit.converter.take();
    rig.kit = kit;
    rig.scanned("a.aa", 2)?;
    rig.kit.tree.put("plain.md", "a note about the ferry");
    space(&rig.kit, 10);
    let report = rig.read()?;
    let short = report.reading.without_room.clone().ok_or("the report counts what was not held")?;
    assert_eq!((short.count, short.free, told(&report).added), (1, 10, 1));
    assert_eq!((report.failures, report.failed), (0, Vec::new()), "a file is said once");
    assert_eq!((held(&rig)?, asked(&rig), rig.kit.found("ferry")?.len()), (Vec::new(), Vec::new(), 1));
    let needs = |told: WithoutRoom| told.named.into_iter().map(|file| file.needed).max();
    let needed = needs(short).ok_or("the file is named with what it needs")?;
    assert!((2 * PAGE_BYTES..5 * PAGE_BYTES).contains(&needed), "{needed} bytes for two pages and one line");
    space(&rig.kit, needed);
    assert_eq!(rig.read()?.reading.without_room.and_then(needs), Some(needed), "nothing would be left");
    space(&rig.kit, needed + 1);
    assert_eq!(rig.read()?.reading, taken(2));
    assert_eq!(texts(&rig, "a.aa")?, texts_of("a.aa", 1..=2));
    Ok(())
}

#[test]
fn a_held_document_whose_file_is_gone_is_held_no_more() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 2)?;
    rig.kit.tree.put("plain.md", "a note about the ferry");
    rig.line.outliner.turn_away(sift_encode::WorkerFault::Unreachable("is gone".to_owned()), usize::MAX, |_| true);
    let report = rig.read()?;
    assert_eq!((report.reading.ended, report.reading.held), (Some(failed("is gone")), back(1, 2)));
    assert_eq!(held(&rig)?, ["a.aa"]);
    rig.kit.tree.remove("a.aa");
    let after = rig.read()?;
    assert_eq!((after.reading, held(&rig)?), (ReadingTold::default(), Vec::new()));
    Ok(())
}

#[test]
fn a_held_document_goes_on_where_it_was_left_without_being_converted_or_drawn_whole_again() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 12)?;
    rig.holding("a.aa", &[9])?;
    let first = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| stored(&rig, "a.aa", 1..=8).is_ok_and(|read| read.len() == 8) || reading.is_finished());
        rig.line.recall().begin("the engine is stopped");
        ended(reading)
    })?;
    assert_eq!((first.reading.held, first.reading.ended), (back(1, 4), Some(recalled())));
    rig.line.recall().end();
    rig.line.end();
    rig.readable("a.aa", 12)?;
    let drawn = rig.drawer.calls().len();
    assert_eq!(rig.read()?.reading, taken(12));
    assert_eq!((rig.converter.calls().len(), texts(&rig, "a.aa")?), (1, texts_of("a.aa", 1..=12)));
    assert_eq!(asked(&rig), pages_of("a.aa", 1..=12), "the outline of page 9 is stored though its text is not");
    let again: Vec<u32> = rig.drawer.calls().into_iter().skip(drawn).flat_map(|call| call.pages).collect();
    assert_eq!(again, [9, 10, 11, 12]);
    Ok(())
}

#[test]
fn a_file_that_holds_scans_is_settled_once_they_have_entered() -> Tested {
    let rig = reading_rig(2)?;
    let one = scan(inner("one.md", "cover of one"), 1, &[1]);
    nest(&rig.converter, "pack.bb", vec![outer("the list"), one, inner("two.md", "a note about the ferry")]);
    rig.kit.tree.put("pack.bb", "the bytes of the pack");
    rig.readable("pack.bb#one.md", 1)?;
    rig.holding("pack.bb#one.md", &[1])?;
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| listed(&rig) == sum(1, 1) || reading.is_finished());
        until(|| rig.kit.found("ferry").is_ok_and(|found| !found.is_empty()) || reading.is_finished());
        assert_eq!(held(&rig).map_err(|failure| failure.to_string())?, ["pack.bb#one.md"]);
        rig.line.let_go("pack.bb#one.md", 1);
        ended(reading)
    })?;
    assert_eq!((told(&report).added, texts(&rig, "pack.bb#one.md")?), (3, texts_of("pack.bb#one.md", [1])));
    let calls = rig.converter.calls().len();
    assert_eq!((rig.read()?.unchanged, rig.converter.calls().len()), (3, calls));
    Ok(())
}

#[test]
fn a_picture_that_was_refused_as_a_whole_is_asked_by_no_other_document() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 1)?;
    rig.lot("a.aa", 1, PageLot::Refused)?;
    assert_eq!(rig.read()?.reading.entered, PagesEntered { refused: 1, ..PagesEntered::default() });
    rig.scanned("b.aa", 1)?;
    rig.drawer.page("b.aa", 1, DrawLot::Like { file: "a.aa".to_owned(), number: 1 });
    assert_eq!(rig.read()?.reading.entered, PagesEntered { refused: 1, ..PagesEntered::default() });
    assert_eq!((asked(&rig).len(), refusals(&rig, "b.aa")?), (1, refusals(&rig, "a.aa")?));
    let shown = |path: &str| {
        Ok::<_, Box<dyn std::error::Error>>(records(&rig, path)?.first().map(|page| page.picture().copied()))
    };
    assert_eq!(shown("a.aa")?, shown("b.aa")?);
    Ok(())
}

pub(crate) struct ListedEarlier {
    pub(crate) tree: Arc<Tree>,
}

impl Source for ListedEarlier {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        let mut listing = self.tree.list(folder)?;
        for file in &mut listing.files {
            file.changed = file.changed.saturating_sub(1);
        }
        Ok(listing)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        self.tree.read(path, from, most)
    }

    fn local(&self, path: &str) -> Option<PathBuf> {
        self.tree.local(path)
    }
}

#[test]
fn a_file_that_changed_since_it_was_listed_is_held_with_the_stamp_it_has() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 1)?;
    let source = Arc::new(ListedEarlier { tree: Arc::clone(&rig.kit.tree) });
    assert_eq!(rig.read_from(source)?.reading, taken(1));
    assert_eq!((texts(&rig, "a.aa")?, held(&rig)?), (texts_of("a.aa", [1]), Vec::new()));
    assert_eq!((rig.read()?.unchanged, rig.converter.calls().len()), (1, 1));
    Ok(())
}

#[test]
fn a_folder_without_pages_to_read_costs_no_drawer_no_call_and_no_file_more_than_without_readers() -> Tested {
    let (with, without) = (reading_rig(1)?, reading_rig(1)?);
    for rig in [&with, &without] {
        rig.kit.tree.put("a.md", "a note about the ferry");
        rig.kit.tree.put("b.aa", "no page to read");
    }
    let read = with.read()?;
    let planned = Plan { converter: without.kit.converter.clone(), ..plan(3, Duration::from_millis(1)) };
    let plain = sync(&without.kit.pool, &without.kit.collection, Arc::<Tree>::clone(&without.kit.tree), planned)?;
    assert_eq!((told(&read), read.reading), (told(&plain), ReadingTold::default()));
    assert_eq!((with.drawer.opened(), asked(&with)), (0, Vec::new()));
    assert_eq!(with.kit.files.faults.paths().len(), without.kit.files.faults.paths().len());
    Ok(())
}
