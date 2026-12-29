use std::collections::HashSet;

use sift_core::hash::ContentHash;
use sift_index::snapshot::Snapshot;
use sift_store::failure::Failure;

use crate::run::Run;

pub(crate) struct HeldHere<'a> {
    pub(crate) run: &'a Run,
    pub(crate) before: &'a Snapshot,
    pub(crate) written_since: HashSet<ContentHash>,
}

impl HeldHere<'_> {
    pub(crate) fn holds(&self, content: &ContentHash) -> Result<bool, Failure> {
        let Some(reading) = &self.run.reading else { return Ok(false) };
        let to_be_read_by_this_sync = reading.holds.of(*content).known();
        Ok(to_be_read_by_this_sync && self.text_lies_in_the_store(content)?)
    }

    fn text_lies_in_the_store(&self, content: &ContentHash) -> Result<bool, Failure> {
        if self.written_since.contains(content) {
            return Ok(true);
        }
        Ok(self.before.holds().document(self.run.collection.working(), content)?.is_some())
    }
}
