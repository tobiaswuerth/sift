use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use sift_core::held::{locked, waited};
use sift_core::time::{Clock, Deadline};

use crate::chain::{Chain, Spec};
pub use crate::signal::Job;
use crate::signal::{Alive, Bulk, Signal, THREAD_IDLE};

struct Slots<T> {
    done: Vec<Option<T>>,
    left: usize,
}

struct Gate<T> {
    slots: Mutex<Slots<T>>,
    changed: Condvar,
}

pub struct Pool {
    signal: Arc<Signal>,
    clock: Arc<dyn Clock>,
}

#[must_use]
pub fn cores() -> usize {
    thread::available_parallelism().map_or(1, usize::from)
}

impl Pool {
    pub fn start(threads: usize, clock: Arc<dyn Clock>) -> std::io::Result<Self> {
        let pool = Self { signal: Arc::new(Signal::default()), clock };
        for number in 0..threads {
            let alive = Alive::enter(&pool.signal);
            let builder = thread::Builder::new().name(format!("sift-pool-{number}"));
            builder.spawn(move || work(&alive))?;
        }
        Ok(pool)
    }

    #[must_use]
    pub fn chain<T: Send + 'static>(&self, specs: Vec<Spec<T>>) -> Arc<Chain<T>> {
        let chain = Arc::new(Chain::new(specs, Arc::clone(&self.signal), Arc::clone(&self.clock)));
        let bulk: Arc<dyn Bulk> = Arc::<Chain<T>>::clone(&chain);
        locked(&self.signal.state).bulk.push(bulk);
        chain
    }

    pub fn release<T: Send + 'static>(&self, chain: &Arc<Chain<T>>) {
        let bulk: Arc<dyn Bulk> = Arc::<Chain<T>>::clone(chain);
        locked(&self.signal.state).bulk.retain(|held| !Arc::ptr_eq(held, &bulk));
    }

    #[must_use]
    pub fn urgent<T: Send + 'static>(&self, deadline: Deadline, jobs: Vec<Job<T>>) -> Vec<Option<T>> {
        let slots = Slots { done: jobs.iter().map(|_| None).collect(), left: jobs.len() };
        let gate = Arc::new(Gate { slots: Mutex::new(slots), changed: Condvar::new() });
        let mut state = locked(&self.signal.state);
        state.living = state.living.saturating_add(1);
        for (place, job) in jobs.into_iter().enumerate() {
            let priority = state.priority(deadline);
            let run = runner(job, place, Arc::clone(&gate), deadline, Arc::clone(&self.clock));
            state.urgent.insert(priority, run);
        }
        drop(state);
        self.signal.stir();
        while !deadline.passed(self.clock.as_ref())
            && let Some(job) = self.next()
        {
            job();
        }
        let mut held = locked(&gate.slots);
        while held.left > 0 && !deadline.passed(self.clock.as_ref()) {
            held = waited(&gate.changed, held, deadline.left(self.clock.as_ref()).min(THREAD_IDLE));
        }
        let done = std::mem::take(&mut held.done);
        drop(held);
        let mut ending = locked(&self.signal.state);
        ending.living = ending.living.saturating_sub(1);
        drop(ending);
        self.signal.stir();
        done
    }

    fn next(&self) -> Option<Job<()>> {
        locked(&self.signal.state).urgent.pop_first().map(|(_, job)| job)
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.signal.stop();
        let mut state = locked(&self.signal.state);
        state.bulk.clear();
        state.urgent.clear();
    }
}

pub struct Alongside<T, R> {
    pub jobs: Vec<Option<T>>,
    pub main: R,
}

pub fn alongside<T: Send, R>(jobs: Vec<impl FnOnce() -> T + Send>, main: impl FnOnce() -> R) -> Alongside<T, R> {
    thread::scope(|scope| {
        let handles: Vec<_> = jobs.into_iter().map(|job| scope.spawn(job)).collect();
        let kept = main();
        Alongside { jobs: handles.into_iter().map(|handle| handle.join().ok()).collect(), main: kept }
    })
}

pub fn rest(span: Duration) {
    thread::sleep(span);
}

pub type Joined = JoinHandle<()>;

pub fn spawned(name: &str, run: impl FnOnce() + Send + 'static) -> std::io::Result<Joined> {
    thread::Builder::new().name(name.to_owned()).spawn(run)
}

fn runner<T: Send + 'static>(
    job: Job<T>,
    place: usize,
    gate: Arc<Gate<T>>,
    deadline: Deadline,
    clock: Arc<dyn Clock>,
) -> Job<()> {
    Box::new(move || {
        if !deadline.passed(clock.as_ref()) {
            finish(&gate, place, catch_unwind(AssertUnwindSafe(job)).ok());
        }
    })
}

fn finish<T>(gate: &Gate<T>, place: usize, mut value: Option<T>) {
    let mut held = locked(&gate.slots);
    held.done.iter_mut().skip(place).take(1).for_each(|slot| *slot = value.take());
    held.left = held.left.saturating_sub(1);
    drop(held);
    gate.changed.notify_all();
}

fn work(alive: &Alive) {
    let signal = alive.signal();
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
            signal.nap(state);
            continue;
        }
        let (bulk, epoch) = (state.bulk.clone(), state.epoch);
        drop(state);
        if bulk.iter().any(|chain| chain.step()) {
            continue;
        }
        let later = locked(&signal.state);
        if later.epoch == epoch && !later.stopping {
            signal.nap(later);
        }
    }
}
