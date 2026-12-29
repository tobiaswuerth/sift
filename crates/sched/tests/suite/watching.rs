use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle, ThreadId};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_sched::chain::Chain;
use sift_testkit::clock::{Still, until};

const READS_INTO_A_WAIT: usize = 2;

#[derive(Default)]
pub(crate) struct Watching {
    still: Still,
    reads: Mutex<HashMap<ThreadId, usize>>,
}

impl Clock for Watching {
    fn now(&self) -> Moment {
        let mut reads = locked(&self.reads);
        let own = reads.entry(thread::current().id()).or_default();
        *own = own.saturating_add(1);
        self.still.now()
    }

    fn rest(&self, span: Duration) {
        self.still.rest(span);
    }
}

impl Watching {
    pub(crate) fn advance(&self, span: Duration) {
        self.still.advance(span);
    }

    pub(crate) fn reads(&self, thread: ThreadId) -> usize {
        locked(&self.reads).get(&thread).copied().unwrap_or(0)
    }

    pub(crate) fn waits_since(&self, thread: ThreadId, reads: usize) {
        until(|| self.reads(thread) >= reads.saturating_add(READS_INTO_A_WAIT));
    }

    pub(crate) fn looks_again<T>(&self, waiter: &JoinHandle<T>, look: impl FnOnce()) {
        let before = self.reads(waiter.thread().id());
        look();
        until(|| self.reads(waiter.thread().id()) > before);
    }
}

pub(crate) fn waiting<T: Send + 'static>(clock: &Watching, wait: impl FnOnce() -> T + Send + 'static) -> JoinHandle<T> {
    let waiter = thread::spawn(wait);
    clock.waits_since(waiter.thread().id(), 0);
    waiter
}

pub(crate) fn taken(chain: &Arc<Chain<u64>>, place: usize, patience: Duration) -> Option<Vec<u64>> {
    let lease = chain.lease(place, patience, &|_, _| true)?;
    let items = lease.units().iter().map(|unit| unit.item).collect();
    lease.finish(Vec::new());
    Some(items)
}

pub(crate) fn taking(clock: &Watching, chain: &Arc<Chain<u64>>, patience: Duration) -> JoinHandle<Option<Vec<u64>>> {
    let chain = Arc::clone(chain);
    waiting(clock, move || taken(&chain, 0, patience))
}
