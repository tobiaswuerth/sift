use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::num::at;
use sift_core::time::Clock;
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_store::clock::SystemClock;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::{Attached, vector_name};
use sift_sync::meaning::encoded;
use sift_testkit::encoder::Fake;

use crate::rig::Rig;

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_millis(20);
const WIDTH: u32 = 128;
const LOST_AND_OWED: [(usize, u64); 3] = [(0, 3), (1, 2), (2, 1)];

fn runs(collection: &Collection) -> Vec<Attached> {
    let mut parts: Vec<Attached> =
        collection.snapshot().manifest().segments.iter().flat_map(|segment| segment.parts.clone()).collect();
    parts.sort_by_key(|part| part.first);
    parts
}

fn assert_whole(collection: &Collection, case: usize) {
    let rows = |run: Attached| (run.first..).take(at(run.rows));
    let covered: Vec<u32> = runs(collection).into_iter().flat_map(rows).collect();
    assert_eq!(covered, [0, 1, 2], "with file {case} lost");
}

fn torn(rig: &Rig, lost: usize) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let segment = rig.craft(&["one amber".to_owned(), "two amber".to_owned(), "three amber".to_owned()])?;
    (0..3).try_for_each(|row| rig.attach_span(segment, row, 1, WIDTH))?;
    let id = runs(&rig.collection).get(lost).ok_or("a vector file")?.id;
    let path = Path::new("store").join(vector_name(segment, id));
    rig.files.inner.faults.damage(&path, 30);
    Ok(path)
}

#[test]
fn whichever_vector_file_is_given_up_its_rows_and_those_after_get_vectors_again() -> Tested {
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("m"));
    for (lost, owed) in LOST_AND_OWED {
        let rig = Rig::new()?;
        let path = torn(&rig, lost)?;
        assert!(rig.collection.turn().forsake(&Failure::Damaged(path), rig.collection.working().deadline));
        let meaning = encoded(&rig.pool, &rig.collection, &encoder, EVERY, &|_| {})?;
        assert_eq!((meaning.encoded, meaning.failed), (owed, None), "with file {lost} lost");
        assert_whole(&rig.collection, lost);
    }
    Ok(())
}

#[test]
fn a_store_opened_without_one_of_its_vector_files_gives_its_rows_and_those_after_vectors_again() -> Tested {
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("m"));
    for (lost, owed) in LOST_AND_OWED {
        let rig = Rig::new()?;
        let path = torn(&rig, lost)?;
        let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
        let files = Arc::new(rig.files.inner.faults.restarted());
        files.remove(&path)?;
        let reopened = Arc::new(Collection::open(files, clock, Path::new("store"), Arc::new(Alone))?);
        assert_eq!(reopened.snapshot().damaged(), [Failure::Missing(path)], "with file {lost} lost");
        let meaning = encoded(&rig.pool, &reopened, &encoder, EVERY, &|_| {})?;
        assert_eq!((meaning.encoded, meaning.failed), (owed, None), "with file {lost} lost");
        assert_whole(&reopened, lost);
    }
    Ok(())
}
