use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::scope;
use std::time::Duration;

use sift_core::held::locked;
use sift_sync::{ReadingTold, sync};
use sift_testkit::clock::{Occurrence, until};
use sift_testkit::kit::nameless;
use sift_testkit::tree::Tree;

use crate::entering_once::ListedEarlier;
use crate::nested::Tested;
use crate::reading_rig::{ReadingRig, all, asked, back, begun, ended, held, listed, reading_rig};
use crate::support::plan;

const NOTES: usize = 21;
const SCANS: u32 = 9;

fn until_recalled(rig: &ReadingRig) -> Occurrence {
    let line = Arc::clone(&rig.line);
    Box::new(move || until(|| line.recall().heeded()))
}

fn note(rig: &ReadingRig, number: usize) {
    rig.kit.tree.put(&format!("note{number}.md"), &format!("note {number} about the ferry"));
}

fn segment_files(rig: &ReadingRig) -> BTreeSet<String> {
    let paths = rig.kit.files.faults.paths().into_iter();
    let shown = |path: std::path::PathBuf| {
        path.strip_prefix(Path::new("store")).map(|path| path.to_string_lossy().replace('\\', "/"))
    };
    paths.filter_map(|path| shown(path).ok()).filter(|name| name.starts_with("seg/")).collect()
}

fn named(rig: &ReadingRig) -> BTreeSet<String> {
    rig.kit.collection.snapshot().manifest().names().into_iter().filter(|name| name.starts_with("seg/")).collect()
}

#[test]
fn a_segment_that_is_merged_away_during_a_long_reading_is_swept_before_the_sync_ends() -> Tested {
    let rig = reading_rig(1)?;
    (0..NOTES).for_each(|number| note(&rig, number));
    rig.read()?;
    let begun_with = named(&rig);
    (NOTES..NOTES + 3).for_each(|number| note(&rig, number));
    rig.scanned("a.aa", 1)?;
    rig.holding("a.aa", &[1])?;
    let mut merged = false;
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| {
            let files = segment_files(&rig);
            merged_away(&begun_with, &files) && files == named(&rig) || reading.is_finished()
        });
        merged = merged_away(&begun_with, &named(&rig)) && segment_files(&rig) == named(&rig) && !reading.is_finished();
        rig.line.let_go("a.aa", 1);
        ended(reading)
    })?;
    assert_eq!((merged, report.reading.entered), (true, all(1)));
    Ok(())
}

fn merged_away(begun_with: &BTreeSet<String>, now: &BTreeSet<String>) -> bool {
    begun_with.intersection(now).count() == 0
}

#[test]
fn a_folder_without_pages_to_read_needs_no_thread_for_the_reading() -> Tested {
    let mut rig = reading_rig(1)?;
    let converter = rig.kit.converter.take();
    rig.kit = nameless()?;
    rig.kit.converter = converter;
    note(&rig, 1);
    rig.kit.tree.put("b.aa", "no page to read");
    let report = rig.read()?;
    assert_eq!((report.added, report.reading, locked(&rig.heard).len()), (2, ReadingTold::default(), 0));
    Ok(())
}

#[test]
fn every_scan_is_converted_and_held_though_none_is_drawn_yet() -> Tested {
    let rig = reading_rig(1)?;
    for number in 1..=SCANS {
        rig.scanned(&format!("b{number}.aa"), 1)?;
        rig.drawer.at_page(&format!("b{number}.aa"), 1, until_recalled(&rig));
    }
    let report = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| listed(&rig).documents == u64::from(SCANS) || reading.is_finished());
        rig.line.recall().begin("a sync was asked for");
        ended(reading)
    })?;
    assert_eq!((rig.converter.calls().len(), held(&rig)?.len()), (9, 9));
    assert_eq!((report.reading.held, asked(&rig).len()), (back(9, 9), 0));
    Ok(())
}

#[test]
fn a_note_that_changed_since_it_was_listed_is_kept_with_the_stamp_it_has() -> Tested {
    let rig = reading_rig(1)?;
    note(&rig, 1);
    let source = Arc::new(ListedEarlier { tree: Arc::clone(&rig.kit.tree) });
    sync(&rig.kit.pool, &rig.kit.collection, source, plan(3, Duration::from_millis(1)))?;
    let reads = rig.kit.tree.reads();
    let again =
        sync(&rig.kit.pool, &rig.kit.collection, Arc::<Tree>::clone(&rig.kit.tree), plan(3, Duration::from_millis(1)))?;
    assert_eq!((again.unchanged, rig.kit.tree.reads()), (1, reads));
    Ok(())
}

fn drawn_in_the_store(rig: &ReadingRig) -> Tested<usize> {
    let (snapshot, io, mut contents) = (rig.kit.collection.snapshot(), rig.kit.collection.working(), BTreeSet::new());
    snapshot.holds().paths(io, &mut |held| {
        contents.insert(held.content);
        Ok(true)
    })?;
    let mut drawn = 0_usize;
    for content in contents {
        let pages = snapshot.holds().pages(io, &content)?.map_or_default(|pages| pages.listed);
        drawn = drawn.saturating_add(pages.iter().filter(|page| page.drawn.is_some()).count());
    }
    Ok(drawn)
}

#[test]
fn what_was_drawn_so_far_is_listed_in_the_store_also_while_the_model_has_no_room() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", SCANS)?;
    rig.line.outliner.seam().crowd();
    let looked = Arc::new(AtomicBool::new(false));
    let last = Arc::clone(&looked);
    rig.drawer.at_page("a.aa", SCANS, Box::new(move || until(|| last.load(Ordering::SeqCst))));
    let (drawn, report) = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| drawn_in_the_store(&rig).is_ok_and(|drawn| drawn == 8) || reading.is_finished());
        let drawn = (drawn_in_the_store(&rig).ok(), asked(&rig));
        looked.store(true, Ordering::SeqCst);
        rig.line.outliner.seam().relieve();
        (drawn, ended(reading))
    });
    assert_eq!((drawn, report?.reading.entered), ((Some(8), Vec::new()), all(9)));
    Ok(())
}
