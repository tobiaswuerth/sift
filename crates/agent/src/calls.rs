use std::collections::{BTreeMap, VecDeque};

use sift_core::time::Moment;
use sift_plan::hosting::{Hosting, ModelId};
use sift_proto::calls::CallWork;
use sift_proto::worker::PictureWindow;

pub const MOST_QUEUED: usize = 1 << 13;
pub const MOST_AN_ENGINE: usize = 128;
pub const MOST_IN_HAND: usize = 1 << 12;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct QueuedCall {
    pub(crate) engine: u32,
    pub(crate) id: u64,
    pub(crate) search: bool,
    pub(crate) units: u64,
    pub(crate) work: CallWork,
    pub(crate) since: Moment,
    pub(crate) lost: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HeldAt {
    Device,
    Pool,
}

pub(crate) struct InHandCall {
    pub(crate) call: QueuedCall,
    pub(crate) hosting: Hosting,
    pub(crate) place: HeldAt,
    pub(crate) sound: bool,
    pub(crate) withdrawn: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PicturesAhead {
    pub(crate) calls: u32,
    pub(crate) bytes: u64,
    doubted: bool,
}

impl QueuedCall {
    const fn doubted(&self) -> bool {
        self.lost > 0
    }
}

impl PicturesAhead {
    fn with(self, call: &QueuedCall) -> Self {
        Self {
            calls: self.calls.saturating_add(1),
            bytes: self.bytes.saturating_add(call.work.picture_bytes()),
            doubted: self.doubted || call.doubted(),
        }
    }

    pub(crate) fn admits(self, call: &QueuedCall, window: PictureWindow) -> bool {
        let then = self.with(call);
        self.calls == 0 || !then.doubted && then.calls <= window.calls && then.bytes <= window.bytes
    }
}

#[derive(Default)]
pub(crate) struct CallQueues {
    waiting: BTreeMap<ModelId, VecDeque<QueuedCall>>,
    in_hand: BTreeMap<u64, InHandCall>,
    next: u64,
}

impl CallQueues {
    pub(crate) fn queue(&mut self, model: ModelId, call: QueuedCall) -> Result<(), QueuedCall> {
        let own = self.queued().filter(|queued| queued.engine == call.engine).count();
        if own >= MOST_AN_ENGINE || self.queued().count() >= MOST_QUEUED {
            return Err(call);
        }
        let queue = self.waiting.entry(model).or_default();
        let before = if call.search { queue.iter().position(|held| !held.search) } else { None };
        match before {
            Some(at) => queue.insert(at, call),
            None => queue.push_back(call),
        }
        Ok(())
    }

    pub(crate) fn requeue(&mut self, model: ModelId, call: QueuedCall) {
        let queue = self.waiting.entry(model).or_default();
        let searches = if call.search { 0 } else { queue.iter().take_while(|held| held.search).count() };
        queue.insert(searches, call);
    }

    pub(crate) fn waiting(&self, model: ModelId) -> impl Iterator<Item = &QueuedCall> {
        self.waiting.get(&model).into_iter().flatten()
    }

    pub(crate) fn queued(&self) -> impl Iterator<Item = &QueuedCall> {
        self.waiting.values().flatten()
    }

    pub(crate) fn pop(&mut self, model: ModelId) -> Option<QueuedCall> {
        self.waiting.get_mut(&model)?.pop_front()
    }

    pub(crate) fn hand(&mut self, held: InHandCall) -> Result<u64, InHandCall> {
        if self.in_hand.len() >= MOST_IN_HAND {
            return Err(held);
        }
        self.next = self.next.saturating_add(1);
        self.in_hand.insert(self.next, held);
        Ok(self.next)
    }

    pub(crate) fn land(&mut self, agent: u64) -> Option<InHandCall> {
        self.in_hand.remove(&agent)
    }

    pub(crate) fn held(&mut self) -> impl Iterator<Item = &mut InHandCall> {
        self.in_hand.values_mut()
    }

    pub(crate) fn drain(&mut self, of: impl Fn(&InHandCall) -> bool) -> Vec<InHandCall> {
        let gone: Vec<u64> = self.in_hand.iter().filter(|(_, held)| of(held)).map(|(agent, _)| *agent).collect();
        gone.into_iter().filter_map(|agent| self.in_hand.remove(&agent)).collect()
    }

    pub(crate) fn withdraw(&mut self, engine: u32, id: Option<u64>) -> Vec<ModelId> {
        let named = |call: &QueuedCall| call.engine == engine && id.is_none_or(|id| call.id == id);
        let mut gone = Vec::new();
        for (model, queue) in &mut self.waiting {
            let before = queue.len();
            queue.retain(|call| !named(call));
            if queue.len() < before {
                gone.push(*model);
            }
        }
        for held in self.in_hand.values_mut().filter(|held| named(&held.call)) {
            held.withdrawn = true;
        }
        gone
    }
}

pub(crate) fn pictures_ahead(calls: &CallQueues, at: Hosting) -> PicturesAhead {
    let own = calls.in_hand.values().filter(|held| held.hosting == at);
    own.fold(PicturesAhead::default(), |ahead, held| ahead.with(&held.call))
}

pub(crate) fn pop_search(calls: &mut CallQueues, model: ModelId) -> Option<QueuedCall> {
    calls.waiting.get_mut(&model)?.pop_front_if(|call| call.search)
}

pub(crate) fn unanswered(calls: &CallQueues) -> usize {
    let wanted = calls.in_hand.values().filter(|held| !held.withdrawn).count();
    calls.queued().count().saturating_add(wanted)
}

pub(crate) fn asked_for(calls: &CallQueues, model: ModelId) -> bool {
    let waiting = calls.waiting.get(&model).is_some_and(|line| !line.is_empty());
    waiting || calls.in_hand.values().any(|held| held.hosting.model == model)
}
