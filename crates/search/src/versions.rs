use sift_core::hash::ContentHash;
use sift_index::snapshot::Snapshot;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::answer::VersionShown;

pub(crate) fn version_shown<'p>(
    snapshot: &Snapshot,
    io: Io<'_>,
    content: &ContentHash,
    paths: impl IntoIterator<Item = &'p str>,
) -> Result<VersionShown, Failure> {
    if snapshot.manifest().listed.documents == 0 {
        return Ok(VersionShown::Newest);
    }
    for path in paths {
        if snapshot.holds().get(io, path)?.is_some_and(|coming| coming.content != *content) {
            return Ok(VersionShown::NewerHeld);
        }
    }
    Ok(VersionShown::Newest)
}
