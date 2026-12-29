use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::checks::CheckRecords;
use sift_model::rechecks::Rechecking;
use sift_proto::worker::SIGN_EVERY;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::greeting::AgentHeard;
use crate::machine::AgentEvent;

const PIECE_PATIENCE: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct ChecksKept {
    pub records: Arc<CheckRecords>,
    pub files: Arc<dyn Files>,
}

impl ChecksKept {
    pub(crate) fn distrust(&self, package: &str) {
        let folder = Path::new(package);
        if let Err(failure) = self.records.forget(self.files.as_ref(), folder) {
            (self.records.told)(folder, &failure);
        }
    }
}

pub(crate) struct Recheck {
    pub(crate) kept: ChecksKept,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) events: SyncSender<AgentHeard>,
    pub(crate) busy: Arc<AtomicBool>,
    pub(crate) stop: Arc<AtomicBool>,
}

impl Recheck {
    fn next_piece(&self) -> Deadline {
        let stopped = || self.stop.load(Ordering::SeqCst);
        while self.busy.load(Ordering::SeqCst) && !stopped() {
            self.clock.rest(SIGN_EVERY);
        }
        Deadline::within(self.clock.as_ref(), if stopped() { Duration::ZERO } else { PIECE_PATIENCE })
    }

    pub(crate) fn run(&self) {
        let ChecksKept { records, files } = &self.kept;
        let rechecking = Rechecking { files: files.as_ref(), records, pace: &|| self.next_piece() };
        let ended = rechecking.run(&mut |altered| {
            let folder = altered.folder.to_string_lossy().into_owned();
            drop(self.events.send(AgentHeard::Event(AgentEvent::Altered { folder, why: altered.why })));
        });
        if let Some(failure) = ended.err().filter(|failure| !matches!(failure, Failure::Late(_))) {
            (records.told)(&records.folder, &failure);
        }
    }
}
