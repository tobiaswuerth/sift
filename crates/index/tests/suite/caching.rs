use sift_index::texts::MOST_CACHED_BYTES;
use sift_index::texts::Texts;
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::manifest::text_name;

use crate::rig::{Rig, Tested, segment};

const LINE: usize = 100 << 10;

fn reads_of(rig: &Rig, texts: &Texts, content: u32) -> Result<u64, Failure> {
    let before = rig.files.faults.reads();
    texts.lines(rig.io(), content, 1, 1)?;
    Ok(rig.files.faults.reads().saturating_sub(before))
}

#[test]
fn a_texts_file_keeps_the_frames_read_last_up_to_half_a_mebibyte_and_none_that_is_larger() -> Tested {
    assert_eq!(MOST_CACHED_BYTES, 512 << 10);
    let rig = Rig::new();
    let collection = rig.collection()?;
    let lines = ["a", "b", "c", "d", "e", "f"].map(|letter| letter.repeat(LINE));
    let long = "z".repeat(MOST_CACHED_BYTES + 1);
    let mut held: Vec<&str> = lines.iter().map(String::as_str).collect();
    held.push(&long);
    let texts = rig.texts(segment(&collection, &held)?.id)?;
    let cold = reads_of(&rig, &texts, 0)?;
    for content in 1..5 {
        assert_eq!(reads_of(&rig, &texts, content)?, cold, "content {content}");
    }
    let warm = reads_of(&rig, &texts, 0)?;
    assert!(warm < cold, "{warm} of {cold}");
    assert_eq!(reads_of(&rig, &texts, 6)?, cold);
    assert_eq!((reads_of(&rig, &texts, 0)?, reads_of(&rig, &texts, 6)?), (warm, cold));
    assert_eq!((reads_of(&rig, &texts, 5)?, reads_of(&rig, &texts, 0)?), (cold, cold));
    assert_eq!((reads_of(&rig, &texts, 2)?, reads_of(&rig, &texts, 5)?), (warm, warm));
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
        let before = rig.files.faults.reads();
        container.whole(io, "frames")?;
        let fetched = rig.files.faults.reads();
        container.whole(io, "frames")?;
        assert_ne!(fetched, before, "{name}");
        assert_eq!(rig.files.faults.reads(), fetched, "{name}");
    }
    Ok(())
}
