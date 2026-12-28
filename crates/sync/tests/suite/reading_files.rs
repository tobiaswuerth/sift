use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::Deadline;
use sift_store::catalog::Stamp;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::pages_name;
use sift_sync::source::{Extract, Listed, Listing, Source};
use sift_sync::{PagesReport, Plan, sync};
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::reader::{page_name, pictured};
use sift_testkit::tree::Tree;

use crate::nested::Tested;
use crate::reading_rig::{ReadingRig, pages_of, reading_rig, texts_of};
use crate::support::plan;

const CHANGED: &str = "`a.aa` changed while it was read: sync again";
const LARGE: u64 = (64 << 20) + 1;

fn scanned(pages: u32) -> Tested<ReadingRig> {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", pages)?;
    rig.kit.sync()?;
    Ok(rig)
}

fn at_page(rig: &ReadingRig, number: u32, event: impl FnOnce(&Tree) + Send + 'static) {
    let tree = Arc::clone(&rig.kit.tree);
    rig.drawer.at_page("a.aa", number, Box::new(move || event(&tree)));
}

#[test]
fn a_file_that_changes_while_its_pages_are_drawn_keeps_what_was_read_and_its_other_pages_wait() -> Tested {
    let rig = scanned(10)?;
    at_page(&rig, 3, |tree| tree.put("a.aa", "other bytes of a.aa"));
    let left = Some(CHANGED.to_owned());
    assert_eq!(rig.read()?, PagesReport { read: 8, left, ..PagesReport::default() });
    assert_eq!((rig.texts("a.aa")?, rig.waiting()), (texts_of("a.aa", 1..=8), 2));
    rig.kit.sync()?;
    assert_eq!((rig.texts("a.aa")?, rig.waiting()), (Vec::new(), 10));
    assert_eq!(rig.read()?, PagesReport { read: 10, ..PagesReport::default() });
    assert_eq!(rig.asked(), pages_of("a.aa", 1..=8).into_iter().chain(pages_of("a.aa", 9..=10)).collect::<Vec<_>>());
    Ok(())
}

#[test]
fn a_file_that_is_gone_or_cannot_be_read_costs_no_page_and_is_named() -> Tested {
    let rig = scanned(2)?;
    rig.scanned("b.aa", 1)?;
    rig.scanned("c.aa", 3)?;
    rig.kit.sync()?;
    rig.kit.tree.remove("a.aa");
    rig.kit.tree.put("c.aa", "other bytes of c.aa");
    let told = rig.read()?;
    let left = told.left.clone().unwrap_or_default();
    assert!(left.starts_with("`a.aa` ") && left.len() > "`a.aa` ".len(), "{left}");
    assert_eq!((told.read, told.refused, rig.waiting()), (1, 0, 5));
    let before = rig.kit.collection.snapshot().manifest().number;
    assert_eq!((rig.read()?.read, rig.kit.collection.snapshot().manifest().number), (0, before));
    Ok(())
}

#[test]
fn a_document_that_two_files_hold_is_read_from_the_one_that_did_not_change() -> Tested {
    let rig = scanned(10)?;
    rig.scanned("z.aa", 10)?;
    rig.kit.tree.put("z.aa", "the bytes of a.aa");
    rig.kit.sync()?;
    assert_eq!(rig.waiting(), 20);
    at_page(&rig, 1, |tree| tree.put("a.aa", "other bytes of a.aa"));
    assert_eq!(rig.read()?, PagesReport { read: 10, ..PagesReport::default() });
    let texts = [texts_of("a.aa", 1..=8), texts_of("z.aa", 9..=10)].concat();
    assert_eq!((rig.texts("z.aa")?, rig.waiting()), (texts, 0));
    Ok(())
}

#[test]
fn a_document_that_no_file_holds_any_more_is_left() -> Tested {
    let rig = scanned(9)?;
    rig.kit.tree.put("left.bin", "");
    rig.kit.tree.remove("a.aa");
    rig.kit.sync()?;
    assert_eq!((rig.waiting(), rig.read()?, rig.asked()), (0, PagesReport::default(), Vec::new()));
    rig.scanned("b.aa", 1)?;
    rig.kit.sync()?;
    assert_eq!((rig.waiting(), rig.read()?), (1, PagesReport { read: 1, ..PagesReport::default() }));
    assert_eq!(rig.asked(), pages_of("b.aa", [1]));
    Ok(())
}

#[test]
fn more_removed_documents_than_are_picked_at_once_hide_none_that_waits() -> Tested {
    let rig = scanned(2)?;
    let removed: Vec<String> = (0..1_030).map(|number| format!("gone{number}.aa")).collect();
    for name in &removed {
        rig.scanned(name, 1)?;
    }
    rig.kit.sync()?;
    for name in &removed {
        rig.kit.tree.remove(name);
    }
    rig.kit.sync()?;
    assert_eq!((rig.waiting(), rig.read()?), (2, PagesReport { read: 2, ..PagesReport::default() }));
    assert_eq!(rig.asked(), pages_of("a.aa", 1..=2));
    Ok(())
}

#[derive(Clone)]
struct Weighty {
    tree: Arc<Tree>,
    size: u64,
    stamp: Arc<AtomicU64>,
    looks: Arc<AtomicU64>,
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
        self.looks.fetch_add(1, Ordering::SeqCst);
        Ok(Extract { bytes, stamp: Stamp { size: self.size, changed: self.stamp.load(Ordering::SeqCst) } })
    }

    fn local(&self, path: &str) -> Option<PathBuf> {
        self.shelf.as_ref().map(|shelf| shelf.join(path))
    }
}

fn weighty(size: u64, shelf: Option<PathBuf>) -> Tested<(ReadingRig, Weighty)> {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 10)?;
    let (stamp, looks) = (Arc::new(AtomicU64::new(1)), Arc::new(AtomicU64::new(0)));
    let source = Weighty { tree: Arc::clone(&rig.kit.tree), size, stamp, looks, shelf };
    let listed = source.clone();
    let converter = rig.kit.converter.clone();
    let planned = Plan { converter, ..plan(3, Duration::from_secs(60)) };
    sync(&rig.kit.pool, &rig.kit.collection, Arc::new(listed), planned)?;
    assert_eq!(rig.waiting(), 10);
    Ok((rig, source))
}

#[test]
fn a_large_file_is_drawn_from_its_own_place_and_checked_again_at_the_first_page() -> Tested {
    let (rig, source) = weighty(LARGE, Some(PathBuf::from("shelf")))?;
    let moved = Arc::clone(&source.stamp);
    rig.drawer.at_page("a.aa", 9, Box::new(move || moved.store(2, Ordering::SeqCst)));
    let left = Some(CHANGED.to_owned());
    assert_eq!(rig.read_from(&source)?, PagesReport { read: 8, left: left.clone(), ..PagesReport::default() });
    let shelf = Path::new("shelf").join("a.aa").to_string_lossy().into_owned();
    let paths: Vec<Option<String>> = rig.drawer.calls().into_iter().map(|call| call.path).collect();
    assert_eq!(paths, [Some(shelf.clone()), Some(shelf)]);
    let again = rig.read_from(&source)?;
    assert_eq!((again, rig.drawer.calls().len()), (PagesReport { left, ..PagesReport::default() }, 2));
    Ok(())
}

#[test]
fn a_large_file_of_a_source_without_a_place_on_this_machine_is_left() -> Tested {
    let (rig, source) = weighty(LARGE, None)?;
    source.looks.store(0, Ordering::SeqCst);
    assert_eq!(rig.read_from(&source)?.left, Some(CHANGED.to_owned()));
    assert_eq!((rig.waiting(), rig.drawer.calls().len()), (10, 0));
    assert_eq!(source.looks.load(Ordering::SeqCst), 1, "a file that is left is not looked at again for its next pages");
    Ok(())
}

#[test]
fn a_file_of_sixty_four_mebibytes_is_still_sent_as_its_bytes() -> Tested {
    let (rig, source) = weighty(LARGE - 1, None)?;
    assert_eq!(rig.read_from(&source)?, PagesReport { read: 10, ..PagesReport::default() });
    assert_eq!(rig.drawer.calls().into_iter().map(|call| call.path).collect::<Vec<_>>(), [None, None]);
    Ok(())
}

fn shows_a_picture(files: &Memory, pages: u32) -> Tested<bool> {
    for path in files.faults.paths() {
        let length = files.length(&path)?;
        let deadline = Deadline::within(&Still::default(), Duration::from_secs(9));
        let bytes = files.read(&path, 0, length, deadline)?;
        for number in 1..=pages {
            let picture = pictured("a.aa", number).map_err(|_damaged| page_name("a.aa", number))?;
            if bytes.windows(picture.pixels().len()).any(|window| window == picture.pixels()) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

#[test]
fn a_kill_at_every_step_leaves_no_picture_and_the_next_reading_asks_for_no_published_page() -> Tested {
    let mut outcomes = Vec::new();
    for crash in 0.. {
        let rig = scanned(6)?;
        let faults = &rig.kit.files.faults;
        faults.crash_at(faults.changes().saturating_add(crash));
        let whole = rig.read().is_ok();
        assert_eq!(whole, !rig.kit.files.faults.crashed(), "crash {crash}");
        let files = Arc::new(rig.kit.files.faults.restarted());
        assert!(!shows_a_picture(&files, 6)?, "crash {crash}");
        let rig = rig.reopened(&files)?;
        let kept = rig.texts("a.aa")?.len();
        let asked = rig.asked().len();
        rig.read()?;
        assert_eq!(rig.asked().len(), asked.saturating_add(6 - kept), "crash {crash}: {kept} pages were kept");
        assert_eq!((rig.texts("a.aa")?, rig.waiting()), (texts_of("a.aa", 1..=6), 0), "crash {crash}");
        outcomes.push(kept);
        if whole {
            break;
        }
    }
    assert!(outcomes.is_sorted() && outcomes.first() == Some(&0) && outcomes.last() == Some(&6), "{outcomes:?}");
    assert!(outcomes.len() > 5, "{outcomes:?}");
    Ok(())
}

#[test]
fn a_damaged_layer_of_pages_is_set_aside_and_the_store_says_that_it_lacks_something() -> Tested {
    let rig = scanned(3)?;
    let layer = rig.kit.collection.snapshot().manifest().pages.first().map(|layer| pages_name(layer.id));
    let file = rig.kit.collection.folder().join(layer.ok_or("a layer of pages")?);
    rig.kit.files.faults.damage(&file, 30);
    let files = Arc::<Memory>::clone(&rig.kit.files);
    let rig = rig.reopened(&files)?;
    assert_eq!(rig.read()?, PagesReport::default());
    let snapshot = rig.kit.collection.snapshot();
    assert_eq!((snapshot.manifest().lacking, snapshot.manifest().pages.len()), (true, 0));
    let heard = locked(&rig.heard).len();
    assert_eq!((rig.read()?, locked(&rig.heard).len()), (PagesReport::default(), heard));
    Ok(())
}
