use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use sift_core::held::locked;
use sift_encode::{CallShape, ModelStanding, ModelTold, WorkOwed};

pub type RoomGate = Box<dyn Fn() -> bool + Send + Sync>;

pub struct FakeSeam {
    told: ModelTold,
    shape: Mutex<CallShape>,
    crowded: AtomicBool,
    gate: RoomGate,
    owed: Mutex<Vec<WorkOwed>>,
}

impl FakeSeam {
    pub(crate) fn new(told: ModelTold, shape: CallShape) -> Self {
        Self::gated(told, shape, Box::new(|| true))
    }

    pub(crate) fn gated(told: ModelTold, shape: CallShape, gate: RoomGate) -> Self {
        let (shape, owed) = (Mutex::new(shape), Mutex::default());
        Self { told, shape, crowded: AtomicBool::new(false), gate, owed }
    }

    pub fn reshape(&self, shape: CallShape) {
        *locked(&self.shape) = shape;
    }

    pub fn crowd(&self) {
        self.crowded.store(true, Ordering::SeqCst);
    }

    pub fn relieve(&self) {
        self.crowded.store(false, Ordering::SeqCst);
    }

    #[must_use]
    pub fn owed(&self) -> Vec<WorkOwed> {
        locked(&self.owed).clone()
    }

    pub(crate) const fn told(&self) -> ModelTold {
        self.told
    }

    pub(crate) fn standing(&self) -> ModelStanding {
        let roomy = !self.crowded.load(Ordering::SeqCst) && (self.gate)();
        let shape = *locked(&self.shape);
        ModelStanding { shape, searched: shape, roomy }
    }

    pub(crate) fn record(&self, owed: WorkOwed) {
        locked(&self.owed).push(owed);
    }
}
