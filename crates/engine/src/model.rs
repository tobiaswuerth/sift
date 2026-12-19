use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::{Clock, Moment};
use sift_encode::Running;
use sift_sched::pool::spawned;
use sift_search::answer::Offer;

use crate::fault::Fault;
use crate::reply::ModelStatus;

pub const MODEL_LOADING: Duration = Duration::from_secs(600);

const UNSET: &str = "no model is set for this home: set one with `sift model FOLDER`";
const RESTART_AFTER: Duration = Duration::from_secs(30);
const MODEL_IDLE: Duration = Duration::from_mins(5);

pub(crate) type Start<M> = Arc<dyn Fn() -> Result<Arc<M>, Fault> + Send + Sync>;

enum ModelStage<M: ?Sized> {
    Idle,
    Loading,
    Ready(Arc<M>),
    Failed { fault: Fault, at: Moment },
}

struct Slotted<M: ?Sized> {
    stage: ModelStage<M>,
    used: Moment,
}

pub(crate) struct ModelSlot<M: ?Sized> {
    kept: Mutex<Slotted<M>>,
    changed: Condvar,
    start: Option<Start<M>>,
    clock: Arc<dyn Clock>,
}

impl<M: Running + ?Sized + 'static> ModelSlot<M> {
    pub(crate) fn new(start: Option<Start<M>>, clock: Arc<dyn Clock>) -> Arc<Self> {
        let kept = Slotted { stage: ModelStage::Idle, used: clock.now() };
        Arc::new(Self { kept: Mutex::new(kept), changed: Condvar::new(), start, clock })
    }

    pub(crate) const fn set(&self) -> bool {
        self.start.is_some()
    }

    pub(crate) fn loaded(self: &Arc<Self>, patience: Duration) -> Result<Arc<M>, Fault> {
        let start = Arc::clone(self.start.as_ref().ok_or_else(|| Fault::Refused(UNSET.to_owned()))?);
        let mut kept = locked(&self.kept);
        if matches!(&kept.stage, ModelStage::Ready(model) if model.broken().is_some()) {
            let broken = std::mem::replace(&mut kept.stage, ModelStage::Idle);
            drop(kept);
            drop(broken);
            kept = locked(&self.kept);
        }
        if matches!(&kept.stage, ModelStage::Failed { at, .. } if self.clock.now().since(*at) >= RESTART_AFTER) {
            kept.stage = ModelStage::Idle;
        }
        if matches!(kept.stage, ModelStage::Idle) {
            let slot = Arc::clone(self);
            spawned("sift-model-start", move || slot.load(start.as_ref()))
                .map_err(|error| Fault::Failed(format!("no thread could be started for the model: {error}")))?;
            kept.stage = ModelStage::Loading;
        }
        kept = awaited(&self.changed, kept, patience, |kept| matches!(kept.stage, ModelStage::Loading));
        kept.used = self.clock.now();
        match &kept.stage {
            ModelStage::Ready(model) => Ok(Arc::clone(model)),
            ModelStage::Failed { fault, .. } => Err(fault.clone()),
            ModelStage::Idle | ModelStage::Loading => Err(Fault::Failed("the model is still loading".to_owned())),
        }
    }

    pub(crate) fn offer(self: &Arc<Self>) -> Offer<M> {
        if !self.set() {
            return Offer::Off;
        }
        match self.loaded(Duration::ZERO) {
            Ok(model) => Offer::Ready(model),
            Err(fault) => Offer::Unready(fault.to_string()),
        }
    }

    fn load(&self, start: &(dyn Fn() -> Result<Arc<M>, Fault> + Send + Sync)) {
        let started = start();
        let mut kept = locked(&self.kept);
        kept.stage = match started {
            Ok(model) => ModelStage::Ready(model),
            Err(fault) => {
                ModelStage::Failed { fault: Fault::failed(fault).at("the model did not start"), at: self.clock.now() }
            }
        };
        kept.used = self.clock.now();
        drop(kept);
        self.changed.notify_all();
    }

    pub(crate) fn rest(&self) {
        let mut kept = locked(&self.kept);
        let now = self.clock.now();
        let ModelStage::Ready(model) = &kept.stage else { return };
        if Arc::strong_count(model) > 1 {
            kept.used = now;
            return;
        }
        if now.since(kept.used) >= MODEL_IDLE {
            let rested = std::mem::replace(&mut kept.stage, ModelStage::Idle);
            drop(kept);
            drop(rested);
        }
    }

    pub(crate) fn status(&self) -> ModelStatus {
        match &locked(&self.kept).stage {
            _ if self.start.is_none() => ModelStatus::Unset,
            ModelStage::Idle => ModelStatus::Unloaded,
            ModelStage::Loading => ModelStatus::Loading,
            ModelStage::Ready(model) => ModelStatus::Ready { device: model.model().device.clone() },
            ModelStage::Failed { fault, .. } => ModelStatus::Failed(fault.to_string()),
        }
    }
}
