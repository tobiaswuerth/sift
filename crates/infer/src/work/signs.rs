use std::collections::BTreeMap;
use std::sync::Mutex;

use sift_core::held::locked;
use sift_proto::worker::{CallAt, LoadAt, MOST_SIGNED, WorkerSign};

#[derive(Default)]
pub struct WorkSigns {
    loading: Mutex<BTreeMap<u32, LoadAt>>,
    running: Mutex<BTreeMap<u64, u32>>,
}

impl WorkSigns {
    pub fn step(&self, load: LoadAt) {
        let mut loading = locked(&self.loading);
        if loading.len() < usize::try_from(MOST_SIGNED).unwrap_or(usize::MAX) || loading.contains_key(&load.model) {
            let prepares = load.prepares || loading.get(&load.model).is_some_and(|before| before.prepares);
            loading.insert(load.model, LoadAt { prepares, ..load });
        }
    }

    pub fn prepare(&self, model: u32) {
        self.step(LoadAt { model, step: 0, steps: 0, prepares: true });
    }

    pub fn settle(&self, model: u32) {
        locked(&self.loading).remove(&model);
    }

    pub fn advance(&self, call: u64, done: u32) {
        let mut running = locked(&self.running);
        if running.len() < usize::try_from(MOST_SIGNED).unwrap_or(usize::MAX) || running.contains_key(&call) {
            running.insert(call, done);
        }
    }

    pub fn end(&self, call: u64) {
        locked(&self.running).remove(&call);
    }

    #[must_use]
    pub fn sign(&self) -> Option<WorkerSign> {
        let loading: Vec<LoadAt> = locked(&self.loading).values().copied().collect();
        let running: Vec<CallAt> =
            locked(&self.running).iter().map(|(id, done)| CallAt { id: *id, done: *done }).collect();
        (!loading.is_empty() || !running.is_empty()).then_some(WorkerSign { loading, running })
    }
}
