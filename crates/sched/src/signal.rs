use std::any::Any;
use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use sift_core::held::{awaited, locked, waited};
use sift_core::time::{Clock, Deadline};

const THREAD_IDLE: Duration = Duration::from_millis(50);
const EXIT_PATIENCE: Duration = Duration::from_secs(5);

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

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Priority {
    deadline: Deadline,
    order: u64,
}

#[derive(Default)]
pub(crate) struct PoolState {
    pub(crate) urgent: BTreeMap<Priority, Job<()>>,
    pub(crate) living: usize,
    pub(crate) bulk: Vec<Arc<dyn Bulk>>,
    pub(crate) epoch: u64,
    pub(crate) stopping: bool,
    alive: usize,
    order: u64,
}

impl PoolState {
    pub(crate) const fn priority(&mut self, deadline: Deadline) -> Priority {
        self.order = self.order.wrapping_add(1);
        Priority { deadline, order: self.order }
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

    pub(crate) fn stop(&self, clock: &dyn Clock) {
        locked(&self.state).stopping = true;
        self.stir();
        let deadline = Deadline::within(clock, self.naps.patience);
        let mut state = locked(&self.state);
        while state.alive > 0 && !deadline.passed(clock) {
            state = waited(&self.exited, state, self.naps.idle);
        }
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

pub(crate) struct Alive(Arc<Signal>);

impl Alive {
    pub(crate) fn enter(signal: &Arc<Signal>) -> Self {
        let mut state = locked(&signal.state);
        state.alive = state.alive.saturating_add(1);
        drop(state);
        Self(Arc::clone(signal))
    }

    pub(crate) fn signal(&self) -> &Signal {
        &self.0
    }
}

impl Drop for Alive {
    fn drop(&mut self) {
        let mut state = locked(&self.0.state);
        state.alive = state.alive.saturating_sub(1);
        drop(state);
        self.0.exited.notify_all();
    }
}
