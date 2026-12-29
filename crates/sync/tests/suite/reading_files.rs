use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_convert::ConvertFault;
use sift_core::time::Deadline;
use sift_store::catalog::Stamp;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_sync::source::{Extract, Listed, Listing, Source};
use sift_testkit::clock::Still;
use sift_testkit::converter::lay;
use sift_testkit::drawer::DrawLot;
use sift_testkit::memory::Memory;
use sift_testkit::reader::{page_name, pictured};
use sift_testkit::tree::Tree;

use crate::nested::{Tested, outer};
use crate::paged::scan;
use crate::reading_rig::{
    CHANGED, ReadingRig, all, asked, back, held, left_unread, pages_of, reading_rig, sorted, texts, texts_of,
};
use crate::staged::Staged;

const LARGE: u64 = (64 << 20) + 1;

fn scanned(pages: u32) -> Tested<ReadingRig> {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", pages)?;
    Ok(rig)
}

fn at_page(rig: &ReadingRig, number: u32, event: impl FnOnce(&Tree) + Send + 'static) {
    let tree = Arc::clone(&rig.kit.tree);
    rig.drawer.at_page("a.aa", number, Box::new(move || event(&tree)));
}

#[test]
fn a_file_that_changes_while_its_pages_are_drawn_is_left_for_the_next_sync() -> Tested {
    let rig = scanned(10)?;
    at_page(&rig, 3, |tree| tree.put("a.aa", "other bytes of a.aa"));
    let report = rig.read()?;
    assert_eq!((report.reading.left, report.reading.entered), (left_unread("a.aa", CHANGED), all(0)));
    assert_eq!((report.failures, held(&rig)?, rig.kit.found("cover")?.len()), (0, vec!["a.aa".to_owned()], 0));
    assert_eq!((rig.read()?.reading.entered, texts(&rig, "a.aa")?), (all(10), texts_of("a.aa", 1..=10)));
    Ok(())
}

#[test]
fn a_file_that_is_gone_or_cannot_be_read_while_it_is_drawn_costs_no_page_and_is_named() -> Tested {
    let rig = scanned(2)?;
    rig.scanned("b.aa", 1)?;
    rig.drawer.page("a.aa", 1, DrawLot::Stops(ConvertFault::Changed("cannot be read: access is denied".to_owned())));
    let report = rig.read()?;
    assert_eq!(report.reading.left, left_unread("a.aa", "cannot be read: access is denied"));
    assert_eq!((report.reading.entered, report.failures, texts(&rig, "b.aa")?), (all(1), 0, texts_of("b.aa", [1])));
    Ok(())
}

#[test]
fn a_file_that_changed_before_the_worker_refused_it_costs_no_page() -> Tested {
    let rig = scanned(2)?;
    at_page(&rig, 1, |tree| tree.put("a.aa", "other bytes, half written"));
    rig.drawer.page("a.aa", 1, DrawLot::Stops(ConvertFault::Refused("is no PDF".to_owned())));
    let report = rig.read()?;
    assert_eq!((report.reading.left, report.reading.entered), (left_unread("a.aa", CHANGED), all(0)));
    Ok(())
}

#[test]
fn a_document_that_two_files_hold_is_drawn_from_the_one_that_did_not_change() -> Tested {
    let rig = scanned(10)?;
    lay(&rig.converter, "z.aa", vec![scan(outer("cover of a.aa"), 10, &(1..=10).collect::<Vec<u32>>())]);
    rig.kit.tree.put("z.aa", "the bytes of a.aa");
    let gone = sift_encode::WorkerFault::Unreachable("is gone".to_owned());
    for number in 1..=10 {
        rig.drawer.page("z.aa", number, DrawLot::Like { file: "a.aa".to_owned(), number });
    }
    rig.line.outliner.turn_away(gone, usize::MAX, |_| true);
    assert_eq!((rig.read()?.reading.held, held(&rig)?.len()), (back(2, 10), 2));
    rig.line.outliner.reach();
    let drawn = rig.drawer.calls().len();
    let source = Staged::over(&rig.kit.tree);
    let tree = Arc::clone(&rig.kit.tree);
    let report = rig.read_from(Arc::new(source.before_reading("a.aa", Box::new(move || tree.touch("a.aa")))))?;
    assert_eq!((report.reading.entered, report.reading.left.count), (all(10), 0));
    let from: BTreeSet<String> = rig.drawer.calls().into_iter().skip(drawn).map(|call| call.name).collect();
    assert_eq!(from, BTreeSet::from(["z.aa".to_owned()]), "the file that changed is not drawn from");
    Ok(())
}

#[derive(Clone)]
struct Weighty {
    tree: Arc<Tree>,
    size: u64,
    stamp: Arc<AtomicU64>,
    shelf: Option<PathBuf>,
}

impl Source for Weighty {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        let mut listing = self.tree.list(folder)?;
        let changed = self.stamp.load(Ordering::SeqCst);
        listing.files.iter_mut().for_each(|file| *file = Listed { size: self.size, changed, ..file.clone() });
        Ok(listing)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        let Extract { bytes, .. } = self.tree.read(path, from, most)?;
        Ok(Extract { bytes, stamp: Stamp { size: self.size, changed: self.stamp.load(Ordering::SeqCst) } })
    }

    fn local(&self, path: &str) -> Option<PathBuf> {
        self.shelf.as_ref().map(|shelf| shelf.join(path))
    }
}

fn weighty(size: u64, shelf: Option<PathBuf>) -> Tested<(ReadingRig, Weighty)> {
    let rig = scanned(10)?;
    let source = Weighty { tree: Arc::clone(&rig.kit.tree), size, stamp: Arc::new(AtomicU64::new(1)), shelf };
    Ok((rig, source))
}

#[test]
fn a_large_file_is_drawn_from_its_own_place_and_checked_at_every_window() -> Tested {
    let (rig, source) = weighty(LARGE, Some(PathBuf::from("shelf")))?;
    let moved = Arc::clone(&source.stamp);
    rig.drawer.at_page("a.aa", 9, Box::new(move || moved.store(2, Ordering::SeqCst)));
    let report = rig.read_from(Arc::new(source.clone()))?;
    assert_eq!((report.reading.left, report.reading.entered), (left_unread("a.aa", CHANGED), all(0)));
    let shelf = Path::new("shelf").join("a.aa").to_string_lossy().into_owned();
    let paths: Vec<Option<String>> = rig.drawer.calls().into_iter().map(|call| call.path).collect();
    assert_eq!(paths, [Some(shelf.clone()), Some(shelf)]);
    assert_eq!(rig.read_from(Arc::new(source))?.reading.entered, all(10));
    Ok(())
}

#[test]
fn a_large_file_of_a_source_without_a_place_on_this_machine_is_left() -> Tested {
    let (rig, source) = weighty(LARGE, None)?;
    assert_eq!(rig.read_from(Arc::new(source))?.reading.left, left_unread("a.aa", CHANGED));
    assert_eq!((held(&rig)?, rig.drawer.calls().len()), (vec!["a.aa".to_owned()], 0));
    Ok(())
}

#[test]
fn a_file_of_sixty_four_mebibytes_is_still_sent_as_its_bytes() -> Tested {
    let (rig, source) = weighty(LARGE - 1, None)?;
    assert_eq!(rig.read_from(Arc::new(source))?.reading.entered, all(10));
    assert_eq!(rig.drawer.calls().into_iter().map(|call| call.path).collect::<Vec<_>>(), [None, None]);
    Ok(())
}

fn pictures_shown(files: &Memory, pages: u32) -> Tested<Vec<u32>> {
    let mut shown = Vec::new();
    for path in files.faults.paths() {
        let length = files.length(&path)?;
        let deadline = Deadline::within(&Still::default(), Duration::from_secs(9));
        let bytes = files.read(&path, 0, length, deadline)?;
        for number in 1..=pages {
            let picture = pictured("a.aa", number).map_err(|_damaged| page_name("a.aa", number))?;
            if bytes.windows(picture.pixels().len()).any(|window| window == picture.pixels()) {
                shown.push(number);
            }
        }
    }
    Ok(shown)
}

#[test]
fn no_picture_of_a_page_is_ever_written_to_the_store() -> Tested {
    let rig = scanned(6)?;
    rig.line.outliner.turn_away(sift_encode::WorkerFault::Unreachable("is gone".to_owned()), 1, |_| true);
    assert_eq!(rig.read()?.reading.held.documents, 1);
    assert_eq!(pictures_shown(&rig.kit.files, 6)?, Vec::<u32>::new(), "a held scan");
    assert_eq!((rig.read()?.reading.entered, pictures_shown(&rig.kit.files, 6)?), (all(6), Vec::new()));
    assert_eq!(sorted(asked(&rig)), sorted(pages_of("a.aa", 1..=6)));
    Ok(())
}
