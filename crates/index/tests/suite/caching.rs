use sift_index::framed::MOST_CACHED_BYTES;
use sift_index::texts::Texts;
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::manifest::text_name;

use crate::lineless::stored;
use crate::rig::{Rig, Tested, segment};

const LINE: usize = 100 << 10;

fn reads_of(rig: &Rig, texts: &Texts, content: u32) -> Result<u64, Failure> {
    let before = rig.files.faults.reads();
    texts.lines(rig.io(), content, 1, 1)?;
    Ok(rig.files.faults.reads().saturating_sub(before))
}

#[test]
fn a_texts_file_keeps_the_frames_read_last_up_to_half_a_mebibyte_and_the_newest_however_large() -> Tested {
    assert_eq!(MOST_CACHED_BYTES, 512 << 10);
    let rig = Rig::new();
    let collection = rig.collection()?;
    let lines = ["a", "b", "c", "d", "e", "f"].map(|letter| letter.repeat(LINE));
    let long = "z".repeat(MOST_CACHED_BYTES + 1);
    let held: Vec<String> = lines.into_iter().chain([long]).collect();
    let texts = rig.texts(stored(&collection, 0, &held)?.id)?;
    let cold = reads_of(&rig, &texts, 0)?;
    for content in 1..5 {
        assert_eq!(reads_of(&rig, &texts, content)?, cold, "content {content}");
    }
    let warm = reads_of(&rig, &texts, 0)?;
    assert!(warm < cold, "{warm} of {cold}");
    assert_eq!(reads_of(&rig, &texts, 6)?, cold);
    assert_eq!((reads_of(&rig, &texts, 6)?, reads_of(&rig, &texts, 0)?), (warm, cold));
    assert_eq!((reads_of(&rig, &texts, 6)?, reads_of(&rig, &texts, 6)?), (cold, warm));
    for content in 1..6 {
        assert_eq!(reads_of(&rig, &texts, content)?, cold, "content {content}");
    }
    assert_eq!(
        (reads_of(&rig, &texts, 1)?, reads_of(&rig, &texts, 0)?, reads_of(&rig, &texts, 1)?),
        (warm, cold, cold)
    );
    Ok(())
}

#[test]
fn frames_that_fill_the_kept_bytes_exactly_all_stay() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let lines = ["a", "b", "c", "d", "e", "f", "g", "h", "i"].map(|letter| letter.repeat(MOST_CACHED_BYTES / 8));
    let texts = rig.texts(stored(&collection, 0, &lines)?.id)?;
    let cold = reads_of(&rig, &texts, 0)?;
    for content in 1..8 {
        assert_eq!(reads_of(&rig, &texts, content)?, cold, "content {content}");
    }
    let warm = reads_of(&rig, &texts, 0)?;
    assert_eq!((cold.saturating_sub(warm), reads_of(&rig, &texts, 8)?, reads_of(&rig, &texts, 0)?), (1, cold, cold));
    Ok(())
}

#[test]
fn what_a_read_fetched_is_kept_for_the_next_read_in_the_normal_and_in_the_bulk_cache() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let made = segment(&collection, &["# One\nalpha\n"])?;
    let path = collection.folder().join(text_name(made.id));
    for (name, io) in [("patient", collection.working()), ("bulk", collection.bulk())] {
        let container = Container::open(io, &path)?;
        let (before, every) = (rig.files.faults.reads(), 0..container.length("frames"));
        container.read(io, "frames", every.clone())?;
        let fetched = rig.files.faults.reads();
        container.read(io, "frames", every)?;
        assert_ne!(fetched, before, "{name}");
        assert_eq!(rig.files.faults.reads(), fetched, "{name}");
    }
    Ok(())
}
