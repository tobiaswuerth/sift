use std::sync::Arc;
use std::thread::scope;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_testkit::clock::until;
use sift_testkit::memory::stalled_read;
use sift_testkit::reader::being_written;

use crate::nested::Tested;
use crate::reading_rig::{ModelHandles, ReadingRig, all, back, begun, ended, reading_rig, restarted, stored};

const PAGES: u32 = 3;
const PAGE_LAYERS: &str = "pages/";
const PLACES: usize = 3;
const MOST_LOOKS: usize = 5_000;

fn with_its_last_page_read() -> Tested<ReadingRig> {
    let rig = reading_rig(PLACES)?;
    rig.scanned("a.aa", PAGES)?;
    rig.holding("a.aa", &[1, 2])?;
    let first = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| stored(&rig, "a.aa", [PAGES]).is_ok_and(|read| read.len() == 1) || reading.is_finished());
        rig.line.recall().begin("another sync was asked for");
        ended(reading)
    })?;
    assert_eq!(first.reading.held, back(1, 2));
    let rig = ReadingRig { line: Arc::new(ModelHandles::of(PLACES)), most_looks: MOST_LOOKS, ..restarted(rig)? };
    rig.readable("a.aa", PAGES)?;
    rig.holding("a.aa", &[2])?;
    Ok(rig)
}

#[test]
fn the_pages_told_as_left_are_those_of_the_reader_though_the_sync_counted_them_before_it_read_one() -> Tested {
    let rig = with_its_last_page_read()?;
    locked(&rig.words).clear();
    let (snapshot, io) = (rig.kit.collection.snapshot(), rig.kit.collection.working());
    assert_eq!(snapshot.pages().records(io, &ContentHash::default())?, Vec::new());
    let counting = stalled_read(&rig.kit.files.faults, PAGE_LAYERS);
    let (met, converter) = (Arc::clone(&counting), Arc::clone(&rig.converter));
    rig.kit.tree.put("late.bb", "a file that is converted once the reading has begun");
    rig.converter.hold();
    rig.line.recall().before_a_look(Box::new(move || {
        converter.release();
        until(|| met.met());
    }));
    let told = scope(|scope| {
        let reading = begun(scope, &rig);
        until(|| being_written(rig.line.fake(), 1).contains(&"a.aa page 2".to_owned()) || reading.is_finished());
        until(|| rig.pages_finished() == 1 || reading.is_finished());
        counting.end();
        until(|| !locked(&rig.words).is_empty() || reading.is_finished());
        rig.readable("a.aa", PAGES).map_err(|failure| failure.to_string())?;
        rig.line.let_go("a.aa", 2);
        ended(reading)
    })?;
    let words: Vec<_> = locked(&rig.words).iter().map(|words| words.reading.held).collect();
    assert_eq!((words, told.reading.entered), (vec![back(1, 1)], all(3)));
    Ok(())
}
