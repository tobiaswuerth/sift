use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_store::failure::Failure;
use sift_sync::source::{Extract, Listing, Source};
use sift_testkit::clock::until;
use sift_testkit::reader::page_name;
use sift_testkit::tree::Tree;

use crate::nested::Tested;
use crate::reading_rig::{ModelHandles, ReadingRig, all, back, reading_rig, recalled};

const HOUR: Duration = Duration::from_secs(3_600);
const SLOW: &str = "z.md";
const NOTES: u64 = 200;
const LOOKS: usize = 40;

struct SlowNote {
    tree: Arc<Tree>,
    line: Arc<ModelHandles>,
    asked: Vec<String>,
}

impl Source for SlowNote {
    fn list(&self, folder: &str) -> Result<Listing, Failure> {
        self.tree.list(folder)
    }

    fn read(&self, path: &str, from: u64, most: u64) -> Result<Extract, Failure> {
        if path == SLOW {
            until(|| self.line.fake().asked(0) == self.asked);
        }
        self.tree.read(path, from, most)
    }

    fn local(&self, path: &str) -> Option<PathBuf> {
        self.tree.local(path)
    }
}

fn hourly() -> Tested<ReadingRig> {
    Ok(ReadingRig { every: HOUR, ..reading_rig(1)? })
}

fn beside_a_slow_note(rig: &ReadingRig, asked: Vec<String>) -> Arc<SlowNote> {
    rig.kit.tree.put(SLOW, "a note about the ferry");
    Arc::new(SlowNote { tree: Arc::clone(&rig.kit.tree), line: Arc::clone(&rig.line), asked })
}

#[test]
fn the_pages_of_a_scan_are_read_while_the_words_of_other_files_are_still_worked_on() -> Tested {
    let rig = hourly()?;
    rig.scanned("a.aa", 1)?;
    let report = rig.read_from(beside_a_slow_note(&rig, vec![page_name("a.aa", 1)]))?;
    assert_eq!((report.added, report.reading.entered), (2, all(1)));
    Ok(())
}

#[test]
fn pages_left_by_an_earlier_sync_are_read_while_the_words_of_new_files_are_still_worked_on() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 1)?;
    rig.line.recall().begin("a sync was asked for");
    let left = rig.read()?.reading;
    assert_eq!((left.held, left.ended), (back(1, 1), Some(recalled())));
    rig.line.recall().end();
    let rig = ReadingRig { every: HOUR, ..rig };
    let report = rig.read_from(beside_a_slow_note(&rig, vec![page_name("a.aa", 1)]))?;
    assert_eq!((report.added, report.reading.entered), (2, all(1)));
    Ok(())
}

#[test]
fn pages_wake_a_sync_once_and_every_other_file_leaves_it_asleep() -> Tested {
    let rig = ReadingRig { most_looks: LOOKS, ..hourly()? };
    rig.scanned("a.aa", 1)?;
    for number in 0..NOTES {
        rig.kit.tree.put(&format!("note{number}.md"), &format!("note {number} about the ferry"));
    }
    let report = rig.read_from(beside_a_slow_note(&rig, vec![page_name("a.aa", 1)]))?;
    assert_eq!((report.added, report.reading.entered), (NOTES + 2, all(1)));
    Ok(())
}

#[test]
fn a_copy_of_a_scan_that_an_earlier_sync_left_wakes_the_reading_too() -> Tested {
    let rig = reading_rig(1)?;
    rig.scanned("a.aa", 1)?;
    rig.line.recall().begin("a sync was asked for");
    assert_eq!(rig.read()?.reading.held, back(1, 1));
    rig.line.recall().end();
    rig.scanned("b.aa", 1)?;
    rig.kit.tree.put("b.aa", "the bytes of a.aa");
    rig.kit.tree.remove("a.aa");
    let rig = ReadingRig { every: HOUR, ..rig };
    let report = rig.read_from(beside_a_slow_note(&rig, vec![page_name("b.aa", 1)]))?;
    assert_eq!(report.reading.entered, all(1));
    Ok(())
}
