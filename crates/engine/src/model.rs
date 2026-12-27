use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::{Clock, Moment, spanned};
use sift_encode::{LOADING, Running};
use sift_model::formula::{Formula, Purpose};
use sift_sched::pool::{Lost, unbroken};
use sift_search::answer::Offer;

use crate::access::Granted;
use crate::fault::Fault;
use crate::reply::ModelStatus;
use crate::starter::Starter;
use crate::veil::said;

const HEARING_OF_ITS_END: Duration = Duration::from_mins(2);
pub const MODEL_LOADING: Duration = LOADING.saturating_add(HEARING_OF_ITS_END);

const STILL_LOADING: &str = "the model is still loading";
const ANEW: &str = "the model has ended and is started anew by the next call that needs it";
const RESTART_AFTER: Duration = Duration::from_secs(30);

pub fn require_kind(formula: &Formula, kind: Purpose) -> Result<(), Fault> {
    if formula.kind == kind {
        return Ok(());
    }
    Err(Fault::Refused(match kind {
        Purpose::Embedding => "this model ranks and does not encode: set it with `sift ranker FOLDER`".to_owned(),
        Purpose::Ranking => "this model encodes and does not rank: set it with `sift model FOLDER`".to_owned(),
    }))
}

pub struct Stationed<M: ?Sized> {
    pub model: Arc<M>,
    pub note: Option<String>,
}

impl<M: Running + ?Sized> Stationed<M> {
    fn status(&self) -> ModelStatus {
        ModelStatus::Ready { device: self.model.model().device.clone(), note: self.note.clone() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anew {
    Failed,
    Stepped,
}

pub type Start<M> = Arc<dyn Fn() -> Result<Stationed<M>, Fault> + Send + Sync>;

enum ModelStage<M: ?Sized> {
    Idle,
    Loading,
    Ready(Stationed<M>),
    Releasing,
    Failed { fault: Fault, at: Moment },
}

struct Slotted<M: ?Sized> {
    stage: ModelStage<M>,
    used: Moment,
    wanted: bool,
    untold: bool,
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
        let kept = Slotted { stage: ModelStage::Idle, used: clock.now(), wanted: false, untold: false };
        Arc::new(Self { kept: Mutex::new(kept), changed: Condvar::new(), start, clock, starter })
    }

    pub fn awaited(self: &Arc<Self>, patience: Duration) -> Option<Result<Arc<M>, Fault>> {
        let mut kept = locked(&self.kept);
        if matches!(&kept.stage, ModelStage::Ready(placed) if placed.model.broken().is_some()) {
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
            ModelStage::Ready(placed) => Some(Ok(Arc::clone(&placed.model))),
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

    fn load(&self, start: &(dyn Fn() -> Result<Stationed<M>, Fault> + Send + Sync)) {
        let started = unbroken(start).map_err(Fault::failed).flatten();
        let mut kept = locked(&self.kept);
        kept.untold = matches!(&started, Ok(Stationed { note: Some(_), .. }));
        kept.stage = match started {
            Ok(placed) => ModelStage::Ready(placed),
            Err(fault) => ModelStage::Failed { fault: unstarted(fault), at: self.clock.now() },
        };
        kept.used = self.clock.now();
        drop(kept);
        self.changed.notify_all();
    }

    fn release(self: &Arc<Self>, mut releasing: MutexGuard<'_, Slotted<M>>) {
        let released = std::mem::replace(&mut releasing.stage, ModelStage::Releasing);
        drop(releasing);
        let gone = unbroken(|| drop(released));
        let mut kept = locked(&self.kept);
        let broke = |lost: Lost| {
            let fault = Fault::failed(lost).at("the model broke off as it was let go");
            ModelStage::Failed { fault, at: self.clock.now() }
        };
        kept.stage = gone.map_or_else(broke, |()| ModelStage::Idle);
        if std::mem::take(&mut kept.wanted)
            && let Err(fault) = self.begin(&mut kept)
        {
            kept.stage = ModelStage::Failed { fault, at: self.clock.now() };
        }
        drop(kept);
        self.changed.notify_all();
    }

    pub fn renew(self: &Arc<Self>, anew: Anew) {
        let mut kept = locked(&self.kept);
        let stepped = |placed: &Stationed<M>| placed.note.is_some() && Arc::strong_count(&placed.model) == 1;
        match &kept.stage {
            ModelStage::Failed { .. } => kept.stage = ModelStage::Idle,
            ModelStage::Ready(placed) if anew == Anew::Stepped && stepped(placed) => self.release(kept),
            ModelStage::Ready(_) | ModelStage::Idle | ModelStage::Loading | ModelStage::Releasing => {}
        }
    }

    pub fn news(&self) -> Option<String> {
        let untold = std::mem::take(&mut locked(&self.kept).untold);
        self.status().note().filter(|_| untold).map(str::to_owned)
    }

    pub fn rest(self: &Arc<Self>, idle: Duration) {
        let mut kept = locked(&self.kept);
        let now = self.clock.now();
        let ModelStage::Ready(placed) = &kept.stage else { return };
        if Arc::strong_count(&placed.model) > 1 {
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
            ModelStage::Ready(placed) => placed
                .model
                .broken()
                .map_or_else(|| placed.status(), |fault| ModelStatus::Failed(format!("{fault}; {ANEW}"))),
            ModelStage::Failed { fault, at } => unready(retried(self.clock.as_ref(), fault, *at)),
        }
    }
}

pub(crate) fn proven<M: Running + ?Sized + 'static>(
    slot: Option<&Arc<ModelSlot<M>>>,
    patience: Duration,
) -> ModelStatus {
    let Some(slot) = slot else { return ModelStatus::Unset };
    match slot.awaited(patience) {
        Some(Ok(model)) => {
            let status = slot.status();
            drop(model);
            status
        }
        Some(Err(fault)) => unready(fault),
        None => ModelStatus::Loading,
    }
}

fn unstarted(fault: Fault) -> Fault {
    let told = if matches!(fault, Fault::Unreachable(_)) { fault } else { Fault::failed(fault) };
    told.at("the model did not start")
}

fn unready(fault: Fault) -> ModelStatus {
    if let Fault::Unreachable(reason) = fault {
        ModelStatus::Unanswered(reason)
    } else {
        ModelStatus::Failed(fault.to_string())
    }
}

fn retried(clock: &dyn Clock, fault: &Fault, at: Moment) -> Fault {
    let left = RESTART_AFTER.saturating_sub(clock.now().since(at));
    let whole = Duration::from_secs(left.as_secs().saturating_add(u64::from(left.subsec_nanos() > 0)));
    if whole.is_zero() {
        return fault.clone().advised("sift tries again with the next call that needs the model");
    }
    fault.clone().advised(format!("sift tries again in {}, or at once with `sift sync`", spanned(whole)))
}
