use std::collections::BTreeMap;

use sift_core::time::Moment;
use sift_plan::hosting::{DeviceId, ModelId};

use crate::known::WorkerKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hand {
    Call { agent: u64, model: ModelId, search: bool, since: Moment },
    Turn { model: ModelId, since: Moment },
}

impl Hand {
    pub(crate) const fn model(&self) -> ModelId {
        match self {
            Self::Call { model, .. } | Self::Turn { model, .. } => *model,
        }
    }

    pub(crate) const fn since(&self) -> Moment {
        match self {
            Self::Call { since, .. } | Self::Turn { since, .. } => *since,
        }
    }
}

pub(crate) struct HandOn {
    pub(crate) device: DeviceId,
    pub(crate) hand: Hand,
}

#[derive(Default)]
pub(crate) struct Hands {
    held: BTreeMap<DeviceId, Hand>,
    aside: BTreeMap<WorkerKey, Hand>,
}

impl Hands {
    pub(crate) fn take(&mut self, device: DeviceId, hand: Hand) {
        self.held.insert(device, hand);
    }

    pub(crate) fn full(&self, device: DeviceId) -> bool {
        self.held.contains_key(&device)
    }

    pub(crate) fn empty(&self) -> bool {
        self.held.is_empty() && self.aside.is_empty()
    }

    pub(crate) fn stand_aside(&mut self, worker: WorkerKey, model: ModelId) {
        if self.held.get(&worker.device).is_some_and(|hand| hand.model() == model) {
            self.aside.extend(self.held.remove(&worker.device).map(|hand| (worker, hand)));
        }
    }

    pub(crate) fn come_back(&mut self, worker: WorkerKey) {
        if !self.full(worker.device) {
            self.held.extend(self.aside.remove(&worker).map(|hand| (worker.device, hand)));
        }
    }

    pub(crate) fn stands_aside(&self, worker: WorkerKey) -> bool {
        self.aside.contains_key(&worker)
    }

    pub(crate) fn end(&mut self, device: DeviceId, over: impl Fn(&Hand) -> bool) {
        self.held.retain(|at, hand| *at != device || !over(hand));
        self.aside.retain(|worker, hand| worker.device != device || !over(hand));
    }

    pub(crate) fn all(&self) -> impl Iterator<Item = HandOn> + '_ {
        let held = self.held.iter().map(|(device, hand)| HandOn { device: *device, hand: *hand });
        held.chain(self.aside.iter().map(|(worker, hand)| HandOn { device: worker.device, hand: *hand }))
    }
}
