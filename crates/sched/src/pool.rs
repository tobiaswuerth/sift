use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use sift_core::held::{locked, waited};
use sift_core::time::{Clock, Deadline};

use crate::chain::{Chain, Spec};

const IDLE: Duration = Duration::from_millis(50);

pub trait Bulk: Send + Sync {
    fn step(&self) -> bool;
}

pub type Job<T> = Box<dyn FnOnce() -> T + Send>;

#[derive(Default)]
struct State {
    urgent: BTreeMap<(Deadline, u64), Job<()>>,
    living: usize,
    bulk: Vec<Arc<dyn Bulk>>,
    epoch: u64,
    order: u64,
    stopping: bool,
}

#[derive(Default)]
pub struct Signal {
    state: Mutex<State>,
    wake: Condvar,
}

impl Signal {
    pub fn stir(&self) {
        locked(&self.state).epoch += 1;
        self.wake.notify_all();
    }

    pub(crate) fn paused(&self) -> bool {
        locked(&self.state).living > 0
    }
}

struct Slots<T> {
    done: Vec<Option<T>>,
    left: usize,
}

pub struct Pool {
    signal: Arc<Signal>,
    clock: Arc<dyn Clock>,
    threads: Vec<JoinHandle<()>>,
}

#[must_use]
pub fn cores() -> usize {
    thread::available_parallelism().map_or(1, usize::from)
}

impl Pool {
    pub fn start(threads: usize, clock: Arc<dyn Clock>) -> std::io::Result<Self> {
        let signal = Arc::new(Signal::default());
        let mut handles = Vec::new();
        for number in 0..threads {
            let signal = Arc::clone(&signal);
            let builder = thread::Builder::new().name(format!("sift-pool-{number}"));
            handles.push(builder.spawn(move || work(&signal))?);
        }
        Ok(Self { signal, clock, threads: handles })
    }

    #[must_use]
    pub fn chain<T: Send + 'static>(&self, specs: Vec<Spec<T>>) -> Arc<Chain<T>> {
        let chain = Arc::new(Chain::new(specs, Arc::clone(&self.signal), Arc::clone(&self.clock)));
        let bulk: Arc<dyn Bulk> = chain.clone();
        locked(&self.signal.state).bulk.push(bulk);
        chain
    }

    pub fn release<T: Send + 'static>(&self, chain: &Arc<Chain<T>>) {
        let bulk: Arc<dyn Bulk> = chain.clone();
        locked(&self.signal.state).bulk.retain(|held| !Arc::ptr_eq(held, &bulk));
    }

    #[must_use]
    pub fn urgent<T: Send + 'static>(&self, deadline: Deadline, jobs: Vec<Job<T>>) -> Vec<Option<T>> {
        let slots = Slots { done: jobs.iter().map(|_| None).collect(), left: jobs.len() };
        let shared = Arc::new((Mutex::new(slots), Condvar::new()));
        let mut state = locked(&self.signal.state);
        state.living += 1;
        for (place, job) in jobs.into_iter().enumerate() {
            let (shared, clock) = (Arc::clone(&shared), Arc::clone(&self.clock));
            state.order += 1;
            let order = state.order;
            let run: Job<()> = Box::new(move || {
                if !deadline.passed(clock.as_ref()) {
                    // A job that unwinds (a library's panic, which the panic hook reports) is answered as none, as
                    // one too late is, and the thread that ran it serves on.
                    finished(&shared, place, catch_unwind(AssertUnwindSafe(job)).ok());
                }
            });
            state.urgent.insert((deadline, order), run);
        }
        drop(state);
        self.signal.stir();
        while !deadline.passed(self.clock.as_ref())
            && let Some(job) = self.next()
        {
            job();
        }
        let mut held = locked(&shared.0);
        while held.left > 0 && !deadline.passed(self.clock.as_ref()) {
            held = waited(&shared.1, held, deadline.left(self.clock.as_ref()).min(IDLE));
        }
        let done = std::mem::take(&mut held.done);
        drop(held);
        locked(&self.signal.state).living -= 1;
        self.signal.stir();
        done
    }

    fn next(&self) -> Option<Job<()>> {
        locked(&self.signal.state).urgent.pop_first().map(|(_, job)| job)
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        locked(&self.signal.state).stopping = true;
        self.signal.stir();
        for handle in self.threads.drain(..) {
            handle.join().ok();
        }
    }
}

pub fn alongside<T: Send, R>(jobs: Vec<impl FnOnce() -> T + Send>, main: impl FnOnce() -> R) -> (Vec<Option<T>>, R) {
    thread::scope(|scope| {
        let handles: Vec<_> = jobs.into_iter().map(|job| scope.spawn(job)).collect();
        let kept = main();
        (handles.into_iter().map(|handle| handle.join().ok()).collect(), kept)
    })
}

pub fn rested(span: Duration) {
    thread::sleep(span);
}

/// A thread started by `spawned`, to be joined by whoever ends its work.
pub type Joined = JoinHandle<()>;

pub fn spawned(name: &str, run: impl FnOnce() + Send + 'static) -> std::io::Result<Joined> {
    thread::Builder::new().name(name.to_owned()).spawn(run)
}

fn finished<T>(shared: &(Mutex<Slots<T>>, Condvar), place: usize, mut value: Option<T>) {
    let mut held = locked(&shared.0);
    held.done.iter_mut().skip(place).take(1).for_each(|slot| *slot = value.take());
    held.left = held.left.saturating_sub(1);
    drop(held);
    shared.1.notify_all();
}

fn work(signal: &Signal) {
    loop {
        let mut state = locked(&signal.state);
        if state.stopping {
            return;
        }
        if let Some((_, job)) = state.urgent.pop_first() {
            drop(state);
            job();
            continue;
        }
        if state.living > 0 {
            drop(waited(&signal.wake, state, IDLE));
            continue;
        }
        let (bulk, epoch) = (state.bulk.clone(), state.epoch);
        drop(state);
        if bulk.iter().any(|chain| chain.step()) {
            continue;
        }
        let state = locked(&signal.state);
        if state.epoch == epoch && !state.stopping {
            drop(waited(&signal.wake, state, IDLE));
        }
    }
}
