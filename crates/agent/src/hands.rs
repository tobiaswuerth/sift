use sift_core::time::Moment;
use sift_plan::hosting::{DeviceId, ModelId};

use crate::known::WorkerKey;

pub(crate) const MOST_IN_ONE_WORKER: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hand {
    Call { agent: u64, model: ModelId },
    Turn { model: ModelId },
}

impl Hand {
    pub(crate) const fn model(&self) -> ModelId {
        match self {
            Self::Call { model, .. } | Self::Turn { model } => *model,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HandAsked {
    Alone,
    Single,
    Ahead,
    Apart,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stance {
    Working,
    Aside,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HandOn {
    pub(crate) worker: WorkerKey,
    pub(crate) hand: Hand,
    pub(crate) since: Moment,
    asked: HandAsked,
    stance: Stance,
    stood: bool,
}

impl HandOn {
    pub(crate) const fn new(worker: WorkerKey, hand: Hand, asked: HandAsked, since: Moment) -> Self {
        Self { worker, hand, since, asked, stance: Stance::Working, stood: false }
    }

    fn of_bulk(&self) -> bool {
        self.asked != HandAsked::Apart
    }

    fn alone(&self) -> bool {
        self.asked == HandAsked::Alone && self.stance == Stance::Working
    }
}

#[derive(Default)]
pub(crate) struct Hands {
    held: Vec<HandOn>,
}

fn others_work(hands: &Hands, worker: WorkerKey) -> bool {
    let beside = |on: &HandOn| on.worker != worker && on.worker.device == worker.device;
    hands.held.iter().any(|on| beside(on) && on.stance == Stance::Working)
}

impl Hands {
    pub(crate) fn take(&mut self, hand: HandOn) {
        self.held.push(hand);
    }

    pub(crate) const fn empty(&self) -> bool {
        self.held.is_empty()
    }

    fn of(&self, worker: WorkerKey) -> impl Iterator<Item = &HandOn> {
        self.held.iter().filter(move |on| on.worker == worker)
    }

    pub(crate) fn admits(&self, worker: WorkerKey, asked: HandAsked) -> bool {
        let searches = self.of(worker).filter(|on| !on.of_bulk()).count();
        let bulk = self.of(worker).filter(|on| on.of_bulk()).count();
        let own = match asked {
            HandAsked::Apart => searches == 0 && !self.of(worker).any(HandOn::alone),
            HandAsked::Single => bulk == 0,
            HandAsked::Ahead => bulk < MOST_IN_ONE_WORKER && !self.of(worker).any(HandOn::alone),
            HandAsked::Alone => searches == 0 && bulk == 0,
        };
        own && !others_work(self, worker)
    }

    pub(crate) fn stand_aside(&mut self, worker: WorkerKey, model: ModelId) {
        let mut own = self.held.iter_mut().filter(|on| on.worker == worker && on.of_bulk()).peekable();
        let Some(first) = own.next_if(|on| on.hand.model() == model) else { return };
        first.stance = Stance::Aside;
        first.stood = true;
        own.for_each(|on| on.stance = Stance::Aside);
    }

    pub(crate) fn come_back(&mut self, worker: WorkerKey) {
        if !others_work(self, worker) {
            self.held.iter_mut().filter(|on| on.worker == worker).for_each(|on| on.stance = Stance::Working);
        }
    }

    pub(crate) fn stands_aside(&self, worker: WorkerKey) -> bool {
        self.of(worker).any(|on| on.stance == Stance::Aside)
    }

    pub(crate) fn stood_aside(&self, call: u64) -> bool {
        let stood = |on: &HandOn| on.stood && matches!(on.hand, Hand::Call { agent, .. } if agent == call);
        self.held.iter().any(stood)
    }

    pub(crate) fn end(&mut self, device: DeviceId, over: impl Fn(&Hand) -> bool) {
        self.held.retain(|on| on.worker.device != device || !over(&on.hand));
    }

    pub(crate) fn all(&self) -> impl Iterator<Item = &HandOn> {
        self.held.iter()
    }
}
