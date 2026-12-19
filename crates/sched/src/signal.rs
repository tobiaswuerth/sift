use std::any::Any;
use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use sift_core::held::{locked, waited};
use sift_core::time::Deadline;

pub(crate) const THREAD_IDLE: Duration = Duration::from_millis(50);
const EXIT_ROUNDS: u32 = 100;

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

#[derive(Default)]
pub(crate) struct Signal {
    pub(crate) state: Mutex<PoolState>,
    pub(crate) wake: Condvar,
    exited: Condvar,
}

impl Signal {
    pub(crate) fn stir(&self) {
        let mut state = locked(&self.state);
        state.epoch = state.epoch.wrapping_add(1);
        drop(state);
        self.wake.notify_all();
    }

    pub(crate) fn paused(&self) -> bool {
        locked(&self.state).living > 0
    }

    pub(crate) fn stop(&self) {
        locked(&self.state).stopping = true;
        self.stir();
        let mut state = locked(&self.state);
        for _ in 0..EXIT_ROUNDS {
            if state.alive == 0 {
                break;
            }
            state = waited(&self.exited, state, THREAD_IDLE);
        }
    }

    pub(crate) fn nap(&self, state: MutexGuard<'_, PoolState>) {
        let held = waited(&self.wake, state, THREAD_IDLE);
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
