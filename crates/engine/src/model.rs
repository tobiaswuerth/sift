use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::{Clock, Moment, spanned};
use sift_encode::Running;
use sift_search::answer::Offer;

use crate::access::Granted;
use crate::fault::Fault;
use crate::reply::ModelStatus;
use crate::starter::Starter;
use crate::veil::said;

pub const MODEL_LOADING: Duration = Duration::from_secs(600);

const STILL_LOADING: &str = "the model is still loading";
const ANEW: &str = "the model has ended and is started anew by the next call that needs it";
const RESTART_AFTER: Duration = Duration::from_secs(30);

pub type Start<M> = Arc<dyn Fn() -> Result<Arc<M>, Fault> + Send + Sync>;

enum ModelStage<M: ?Sized> {
    Idle,
    Loading,
    Ready(Arc<M>),
    Releasing,
    Failed { fault: Fault, at: Moment },
}

struct Slotted<M: ?Sized> {
    stage: ModelStage<M>,
    used: Moment,
    wanted: bool,
}

pub struct ModelSlot<M: ?Sized> {
    kept: Mutex<Slotted<M>>,
    changed: Condvar,
    start: Start<M>,
    clock: Arc<dyn Clock>,
    starter: Starter,
}

impl<M: Running + ?Sized + 'static> ModelSlot<M> {
    pub fn new(start: Start<M>, clock: Arc<dyn Clock>, starter: Starter) -> Arc<Self> {
        let kept = Slotted { stage: ModelStage::Idle, used: clock.now(), wanted: false };
        Arc::new(Self { kept: Mutex::new(kept), changed: Condvar::new(), start, clock, starter })
    }

    pub fn loaded(self: &Arc<Self>, patience: Duration) -> Result<Arc<M>, Fault> {
        self.awaited(patience).unwrap_or_else(|| Err(Fault::Failed(STILL_LOADING.to_owned())))
    }

    pub fn awaited(self: &Arc<Self>, patience: Duration) -> Option<Result<Arc<M>, Fault>> {
        let mut kept = locked(&self.kept);
        if matches!(&kept.stage, ModelStage::Ready(model) if model.broken().is_some()) {
            self.release(kept);
            kept = locked(&self.kept);
        }
        if matches!(&kept.stage, ModelStage::Failed { at, .. } if self.clock.now().since(*at) >= RESTART_AFTER) {
            kept.stage = ModelStage::Idle;
        }
        if matches!(kept.stage, ModelStage::Idle)
            && let Err(fault) = self.begin(&mut kept)
        {
            return Some(Err(fault));
        }
        if matches!(kept.stage, ModelStage::Releasing) {
            kept.wanted = true;
        }
        let pending = |held: &mut Slotted<M>| matches!(held.stage, ModelStage::Loading | ModelStage::Releasing);
        kept = awaited(&self.changed, kept, patience, pending);
        kept.used = self.clock.now();
        match &kept.stage {
            ModelStage::Ready(model) => Some(Ok(Arc::clone(model))),
            ModelStage::Failed { fault, at } => Some(Err(retried(self.clock.as_ref(), fault, *at))),
            ModelStage::Idle | ModelStage::Loading | ModelStage::Releasing => None,
        }
    }

    pub fn offer(self: &Arc<Self>, reach: &Granted) -> Offer<M> {
        match self.awaited(Duration::ZERO) {
            Some(Ok(model)) => Offer::Ready(model),
            Some(Err(fault)) => Offer::Unready(said(reach, &fault)),
            None => Offer::Unready(STILL_LOADING.to_owned()),
        }
    }

    fn begin(self: &Arc<Self>, kept: &mut Slotted<M>) -> Result<(), Fault> {
        let (slot, start) = (Arc::clone(self), Arc::clone(&self.start));
        (self.starter)("sift-model-start".to_owned(), Box::new(move || slot.load(start.as_ref())))
            .map_err(|error| Fault::Failed(format!("no thread could be started for the model: {error}")))?;
        kept.stage = ModelStage::Loading;
        Ok(())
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

    fn release(self: &Arc<Self>, mut releasing: MutexGuard<'_, Slotted<M>>) {
        let released = std::mem::replace(&mut releasing.stage, ModelStage::Releasing);
        drop(releasing);
        drop(released);
        let mut kept = locked(&self.kept);
        kept.stage = ModelStage::Idle;
        if std::mem::take(&mut kept.wanted)
            && let Err(fault) = self.begin(&mut kept)
        {
            kept.stage = ModelStage::Failed { fault, at: self.clock.now() };
        }
        drop(kept);
        self.changed.notify_all();
    }

    pub fn renew(&self) {
        let mut kept = locked(&self.kept);
        if matches!(kept.stage, ModelStage::Failed { .. }) {
            kept.stage = ModelStage::Idle;
        }
    }

    pub fn rest(self: &Arc<Self>, idle: Duration) {
        let mut kept = locked(&self.kept);
        let now = self.clock.now();
        let ModelStage::Ready(model) = &kept.stage else { return };
        if Arc::strong_count(model) > 1 {
            kept.used = now;
            return;
        }
        if now.since(kept.used) >= idle {
            self.release(kept);
        }
    }

    pub fn status(&self) -> ModelStatus {
        match &locked(&self.kept).stage {
            ModelStage::Idle | ModelStage::Releasing => ModelStatus::Unloaded,
            ModelStage::Loading => ModelStatus::Loading,
            ModelStage::Ready(model) => model.broken().map_or_else(
                || ModelStatus::Ready { device: model.model().device.clone() },
                |fault| ModelStatus::Failed(format!("{fault}; {ANEW}")),
            ),
            ModelStage::Failed { fault, at } => {
                ModelStatus::Failed(retried(self.clock.as_ref(), fault, *at).to_string())
            }
        }
    }
}

pub(crate) fn proven<M: Running + ?Sized + 'static>(
    slot: Option<&Arc<ModelSlot<M>>>,
    patience: Duration,
) -> ModelStatus {
    let Some(slot) = slot else { return ModelStatus::Unset };
    match slot.awaited(patience) {
        Some(Ok(model)) => ModelStatus::Ready { device: model.model().device.clone() },
        Some(Err(fault)) => ModelStatus::Failed(fault.to_string()),
        None => ModelStatus::Loading,
    }
}

fn retried(clock: &dyn Clock, fault: &Fault, at: Moment) -> Fault {
    let left = RESTART_AFTER.saturating_sub(clock.now().since(at));
    let whole = Duration::from_secs(left.as_secs().saturating_add(u64::from(left.subsec_nanos() > 0)));
    Fault::Failed(format!("{fault}; sift tries again in {}, or at once with `sift sync`", spanned(whole)))
}
