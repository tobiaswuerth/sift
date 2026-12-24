use std::any::Any;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use sift_core::held::{awaited, locked, waited};
use sift_core::time::{Clock, Deadline};

const THREAD_IDLE: Duration = Duration::from_millis(50);
const EXIT_PATIENCE: Duration = Duration::from_secs(5);
pub const MOST_SPARE: usize = 1 << 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Naps {
    pub idle: Duration,
    pub patience: Duration,
}

impl Default for Naps {
    fn default() -> Self {
        Self { idle: THREAD_IDLE, patience: EXIT_PATIENCE }
    }
}

pub type Job<T> = Box<dyn FnOnce() -> T + Send>;

pub(crate) fn said(payload: &(dyn Any + Send)) -> String {
    let text = payload.downcast_ref::<&str>().map(|text| (*text).to_owned());
    text.or_else(|| payload.downcast_ref::<String>().cloned()).unwrap_or_else(|| "it gave no reason".to_owned())
}

pub(crate) trait Bulk: Send + Sync {
    fn step(&self) -> bool;
}

#[derive(Clone)]
pub(crate) struct Enrolled {
    pub(crate) chain: Arc<dyn Bulk>,
    pub(crate) grip: Arc<()>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Priority {
    deadline: Deadline,
    order: u64,
}

pub(crate) struct Spared {
    pub(crate) caller: u64,
    pub(crate) stint: Job<()>,
}

#[derive(Default)]
pub(crate) struct PoolState {
    pub(crate) urgent: BTreeMap<Priority, Job<()>>,
    pub(crate) living: usize,
    pub(crate) bulk: Vec<Enrolled>,
    pub(crate) spare: VecDeque<Spared>,
    pub(crate) epoch: u64,
    pub(crate) stopping: bool,
    alive: BTreeSet<String>,
    order: u64,
}

impl PoolState {
    pub(crate) const fn numbered(&mut self) -> u64 {
        self.order = self.order.wrapping_add(1);
        self.order
    }

    pub(crate) const fn priority(&mut self, deadline: Deadline) -> Priority {
        Priority { deadline, order: self.numbered() }
    }

    pub(crate) fn dismissed(&mut self, chain: &Arc<dyn Bulk>) -> Option<Enrolled> {
        let place = self.bulk.iter().position(|enrolled| Arc::ptr_eq(&enrolled.chain, chain))?;
        Some(self.bulk.remove(place))
    }

    pub(crate) fn spared(&mut self, spared: Spared) -> Option<Spared> {
        if self.spare.len() >= MOST_SPARE {
            return Some(spared);
        }
        self.spare.push_back(spared);
        None
    }

    pub(crate) fn taken_back(&mut self, caller: u64) -> Option<Spared> {
        let place = self.spare.iter().position(|spared| spared.caller == caller)?;
        self.spare.remove(place)
    }
}

pub(crate) struct Signal {
    naps: Naps,
    pub(crate) state: Mutex<PoolState>,
    pub(crate) wake: Condvar,
    exited: Condvar,
}

impl Signal {
    pub(crate) fn new(naps: Naps) -> Self {
        Self { naps, state: Mutex::default(), wake: Condvar::new(), exited: Condvar::new() }
    }

    pub(crate) const fn naps(&self) -> Naps {
        self.naps
    }

    pub(crate) fn stir(&self) {
        let mut state = locked(&self.state);
        state.epoch = state.epoch.wrapping_add(1);
        drop(state);
        self.wake.notify_all();
    }

    pub(crate) fn paused(&self) -> bool {
        locked(&self.state).living > 0
    }

    pub(crate) fn staff(&self) -> usize {
        locked(&self.state).alive.len()
    }

    pub(crate) fn stop(&self) {
        locked(&self.state).stopping = true;
        self.stir();
    }

    pub(crate) fn left(&self) -> Vec<String> {
        let state = self.outwaited(&self.exited, |state| !state.alive.is_empty());
        state.alive.iter().cloned().collect()
    }

    pub(crate) fn outwaited(
        &self,
        signal: &Condvar,
        pending: impl FnMut(&mut PoolState) -> bool,
    ) -> MutexGuard<'_, PoolState> {
        awaited(signal, locked(&self.state), self.naps.patience, pending)
    }

    pub(crate) fn nap(&self, state: MutexGuard<'_, PoolState>, clock: &dyn Clock) {
        let deadline = Deadline::within(clock, self.naps.idle);
        let held = waited(&self.wake, state, deadline.left(clock));
        drop(held);
    }

    pub(crate) fn rest(&self, state: MutexGuard<'_, PoolState>, clock: &dyn Clock, epoch: u64) {
        let deadline = Deadline::within(clock, self.naps.idle);
        let held = awaited(&self.wake, state, deadline.left(clock), |state| state.epoch == epoch && !state.stopping);
        drop(held);
    }
}

pub(crate) fn let_go(signal: &Signal, enrolled: Enrolled) {
    let Enrolled { chain, grip } = enrolled;
    drop(chain);
    if Arc::into_inner(grip).is_some() {
        signal.stir();
    }
}

pub(crate) struct Living<'a>(&'a Signal);

impl<'a> Living<'a> {
    pub(crate) fn enter(signal: &'a Signal) -> Self {
        let mut state = locked(&signal.state);
        state.living = state.living.saturating_add(1);
        drop(state);
        Self(signal)
    }
}

impl Drop for Living<'_> {
    fn drop(&mut self) {
        let mut state = locked(&self.0.state);
        state.living = state.living.saturating_sub(1);
        drop(state);
        self.0.stir();
    }
}

pub(crate) struct Alive {
    signal: Arc<Signal>,
    name: String,
}

impl Alive {
    pub(crate) fn enter(signal: &Arc<Signal>, name: String) -> Self {
        locked(&signal.state).alive.insert(name.clone());
        Self { signal: Arc::clone(signal), name }
    }

    pub(crate) fn signal(&self) -> &Signal {
        &self.signal
    }
}

impl Drop for Alive {
    fn drop(&mut self) {
        let mut state = locked(&self.signal.state);
        state.alive.remove(&self.name);
        drop(state);
        self.signal.exited.notify_all();
    }
}
