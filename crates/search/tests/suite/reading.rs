use std::time::Duration;

use sift_core::time::Deadline;
use sift_store::files::Io;
use sift_testkit::kit::Kit;

pub(crate) fn io(kit: &Kit) -> Io<'_> {
    kit.collection.io(Deadline::within(kit.clock.as_ref(), Duration::from_secs(30)))
}
