use sift_store::container::Container;
use sift_store::manifest::text_name;

use crate::rig::{Rig, Tested, segment};

#[test]
fn what_a_read_fetched_is_kept_for_the_next_read_in_the_normal_and_in_the_bulk_cache() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let made = segment(&collection, &["# One\nalpha\n"])?;
    let path = collection.folder().join(text_name(made.id));
    for (name, io) in [("patient", collection.patient()), ("bulk", collection.bulk())] {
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
