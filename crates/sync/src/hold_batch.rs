use std::collections::BTreeMap;
use std::sync::Mutex;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_index::collection::Collection;
use sift_index::entering::write_holds;
use sift_store::catalog::Entry;
use sift_store::failure::Failure;
use sift_store::hold_changes::WrittenHolds;
use sift_store::holds::NewHold;

use crate::disk_ledger::DiskPromise;

const MOST_BATCH: u64 = 8 << 20;

pub(crate) struct PackedHold {
    pub(crate) hold: NewHold,
    pub(crate) entry: Entry,
    pub(crate) bytes: u64,
    pub(crate) promise: DiskPromise,
}

#[derive(Default)]
struct WaitingHolds {
    holds: BTreeMap<ContentHash, NewHold>,
    entries: Vec<Entry>,
    promises: Vec<DiskPromise>,
    bytes: u64,
}

#[derive(Default)]
pub(crate) struct HoldBatch {
    waiting: Mutex<WaitingHolds>,
}

pub(crate) struct WrittenBatch {
    pub(crate) holds: WrittenHolds,
    pub(crate) entries: Vec<Entry>,
}

impl WaitingHolds {
    fn write(&mut self, collection: &Collection) -> Result<Option<WrittenBatch>, Failure> {
        let Self { holds, entries, promises, .. } = std::mem::take(self);
        if holds.is_empty() {
            return Ok(None);
        }
        let written = write_holds(collection, &holds)?;
        drop(promises);
        Ok(written.map(|layer| WrittenBatch { holds: layer, entries }))
    }
}

impl HoldBatch {
    pub(crate) fn add(&self, collection: &Collection, packed: PackedHold) -> Result<Vec<WrittenBatch>, Failure> {
        let (mut waiting, mut written) = (locked(&self.waiting), Vec::new());
        let PackedHold { hold, entry, bytes, promise } = packed;
        if waiting.bytes.saturating_add(bytes) > MOST_BATCH {
            written.extend(waiting.write(collection)?);
        }
        waiting.bytes = waiting.bytes.saturating_add(bytes);
        waiting.holds.insert(hold.document.content, hold);
        waiting.entries.push(entry);
        waiting.promises.push(promise);
        if waiting.bytes >= MOST_BATCH {
            written.extend(waiting.write(collection)?);
        }
        Ok(written)
    }

    pub(crate) fn write(&self, collection: &Collection) -> Result<Option<WrittenBatch>, Failure> {
        locked(&self.waiting).write(collection)
    }
}
