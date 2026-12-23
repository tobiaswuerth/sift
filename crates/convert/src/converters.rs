use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_proto::message::SkippedFile;
use sift_proto::readout::Readout;

use crate::fault::ConvertFault;
use crate::kind;
use crate::role::{Allotment, Converter, ConverterKind};
use crate::worker::Process;

pub const MEMORY_CAP: u64 = 512 << 20;
pub const CONVERT_IDLE: Duration = Duration::from_mins(5);
pub const CONVERT_DEADLINE: Duration = Duration::from_secs(30);

pub type Opener = Arc<dyn Fn() -> Result<Arc<dyn Converter>, ConvertFault> + Send + Sync>;

struct Slot {
    worker: Option<Arc<dyn Converter>>,
    used: Moment,
}

pub struct Converters {
    kept: Mutex<Slot>,
    clock: Arc<dyn Clock>,
    open: Opener,
    idle: Duration,
    allotment: Allotment,
}

impl Converters {
    #[must_use]
    pub fn spawned(program: &Path, clock: Arc<dyn Clock>, patience: Duration, memory: u64) -> Arc<Self> {
        let (path, timer) = (program.to_path_buf(), Arc::clone(&clock));
        let open = move || {
            let worker = Process::start(&path, patience, Some(memory), Arc::clone(&timer))?;
            let held: Arc<dyn Converter> = Arc::new(worker);
            Ok(held)
        };
        Self::new(Arc::new(open), clock, CONVERT_IDLE, Allotment { memory, patience })
    }

    #[must_use]
    pub fn new(open: Opener, clock: Arc<dyn Clock>, idle: Duration, allotment: Allotment) -> Arc<Self> {
        let slot = Slot { worker: None, used: clock.now() };
        Arc::new(Self { kept: Mutex::new(slot), clock, open, idle, allotment })
    }

    pub fn rest(&self) {
        let mut slot = locked(&self.kept);
        let Some(worker) = slot.worker.as_ref() else { return };
        if Arc::strong_count(worker) > 1 {
            slot.used = self.clock.now();
            return;
        }
        if self.clock.now().since(slot.used) >= self.idle {
            let rested = slot.worker.take();
            drop(slot);
            drop(rested);
        }
    }

    fn active(&self) -> Result<Arc<dyn Converter>, ConvertFault> {
        let mut slot = locked(&self.kept);
        let broken = slot.worker.as_ref().is_some_and(|worker| worker.broken().is_some());
        if broken {
            let old = slot.worker.take();
            drop(slot);
            drop(old);
            slot = locked(&self.kept);
        }
        if let Some(worker) = &slot.worker {
            let held = Arc::clone(worker);
            slot.used = self.clock.now();
            return Ok(held);
        }
        let opened = (self.open)()?;
        slot.worker = Some(Arc::clone(&opened));
        slot.used = self.clock.now();
        Ok(opened)
    }

    fn retire(&self, worker: &Arc<dyn Converter>) {
        let mut slot = locked(&self.kept);
        let old = slot.worker.take_if(|held| Arc::ptr_eq(held, worker));
        drop(slot);
        drop(old);
    }

    fn passed(
        &self,
        ask: impl FnOnce(&dyn Converter) -> Result<Vec<Readout>, ConvertFault>,
    ) -> Result<Vec<Readout>, ConvertFault> {
        let worker = self.active()?;
        let outcome = ask(worker.as_ref());
        if outcome.as_ref().is_err_and(ConvertFault::ends_worker) {
            self.retire(&worker);
        }
        outcome
    }
}

impl Converter for Converters {
    fn kind(&self, name: &str) -> Option<ConverterKind> {
        kind::kind(name)
    }

    fn allotment(&self) -> Allotment {
        self.allotment
    }

    fn convert(&self, name: &str, bytes: Vec<u8>, skipped: &[SkippedFile]) -> Result<Vec<Readout>, ConvertFault> {
        self.passed(|worker| worker.convert(name, bytes, skipped))
    }

    fn convert_file(
        &self,
        name: &str,
        file: &Path,
        size: u64,
        skipped: &[SkippedFile],
    ) -> Result<Vec<Readout>, ConvertFault> {
        self.passed(|worker| worker.convert_file(name, file, size, skipped))
    }
}
