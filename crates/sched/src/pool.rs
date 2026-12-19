use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use sift_core::held::{locked, waited};
use sift_core::time::{Clock, Deadline};

use crate::chain::{Chain, Spec};
use crate::signal::{Alive, Bulk, Signal, said};
pub use crate::signal::{Job, Naps};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lost {
    Late,
    Broke(String),
}

impl fmt::Display for Lost {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Late => formatter.write_str("the deadline passed before the work was done"),
            Self::Broke(why) => write!(formatter, "the work broke off: {why}"),
        }
    }
}

impl std::error::Error for Lost {}

pub type Task = Box<dyn FnOnce() + Send>;
pub type Spawn<'a> = &'a dyn Fn(String, Task) -> std::io::Result<()>;

struct Gate {
    left: Mutex<usize>,
    changed: Condvar,
    deadline: Deadline,
    clock: Arc<dyn Clock>,
}

impl Gate {
    fn new(left: usize, deadline: Deadline, clock: Arc<dyn Clock>) -> Self {
        Self { left: Mutex::new(left), changed: Condvar::new(), deadline, clock }
    }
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
        Self::staffed(threads, clock, &|name, work| spawned(&name, work).map(|_running| ()))
    }

    pub fn staffed(threads: usize, clock: Arc<dyn Clock>, spawn: Spawn<'_>) -> std::io::Result<Self> {
        Self::paced(threads, clock, Naps::default(), spawn)
    }

    pub fn paced(threads: usize, clock: Arc<dyn Clock>, naps: Naps, spawn: Spawn<'_>) -> std::io::Result<Self> {
        let pool = Self { signal: Arc::new(Signal::new(naps)), clock };
        for number in 0..threads {
            let alive = Alive::enter(&pool.signal);
            let tick = Arc::clone(&pool.clock);
            spawn(format!("sift-pool-{number}"), Box::new(move || work(&alive, tick.as_ref())))?;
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
    pub fn urgent<T: Send + 'static>(&self, deadline: Deadline, jobs: Vec<Job<T>>) -> Vec<Result<T, Lost>> {
        if deadline.passed(self.clock.as_ref()) {
            return jobs.iter().map(|_| Err(Lost::Late)).collect();
        }
        let slots: Vec<_> = jobs.iter().map(|_| Arc::new(Mutex::new(Err(Lost::Late)))).collect();
        let gate = Arc::new(Gate::new(jobs.len(), deadline, Arc::clone(&self.clock)));
        let mut state = locked(&self.signal.state);
        state.living = state.living.saturating_add(1);
        let mut waiting = Vec::new();
        for (job, slot) in jobs.into_iter().zip(&slots) {
            let priority = state.priority(deadline);
            let run = runner(job, Arc::clone(slot), Arc::clone(&gate));
            state.urgent.insert(priority, run);
            waiting.push(priority);
        }
        drop(state);
        self.signal.stir();
        while !deadline.passed(self.clock.as_ref()) {
            let Some(job) = self.next() else { break };
            job();
        }
        let mut held = locked(&gate.left);
        while *held > 0 && !deadline.passed(self.clock.as_ref()) {
            held = waited(&gate.changed, held, deadline.left(self.clock.as_ref()).min(self.signal.naps().idle));
        }
        drop(held);
        let done = slots.iter().map(|slot| std::mem::replace(&mut *locked(slot), Err(Lost::Late))).collect();
        let mut ending = locked(&self.signal.state);
        for priority in waiting {
            ending.urgent.remove(&priority);
        }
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
        self.signal.stop(self.clock.as_ref());
        let mut state = locked(&self.signal.state);
        state.bulk.clear();
        state.urgent.clear();
    }
}

pub struct Alongside<T, R> {
    pub jobs: Vec<Result<T, Lost>>,
    pub main: R,
}

fn broke(payload: &(dyn std::any::Any + Send)) -> Lost {
    Lost::Broke(said(payload))
}

pub fn alongside<T: Send, R>(jobs: Vec<impl FnOnce() -> T + Send>, main: impl FnOnce() -> R) -> Alongside<T, R> {
    thread::scope(|scope| {
        let handles: Vec<_> = jobs.into_iter().map(|job| scope.spawn(job)).collect();
        let kept = main();
        let ended = handles.into_iter().map(|handle| handle.join().map_err(|payload| broke(payload.as_ref())));
        Alongside { jobs: ended.collect(), main: kept }
    })
}

pub type Joined = JoinHandle<()>;

pub fn spawned(name: &str, run: impl FnOnce() + Send + 'static) -> std::io::Result<Joined> {
    if name.contains('\0') {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "a thread name cannot hold a null byte"));
    }
    thread::Builder::new().name(name.to_owned()).spawn(run)
}

fn runner<T: Send + 'static>(job: Job<T>, slot: Arc<Mutex<Result<T, Lost>>>, gate: Arc<Gate>) -> Job<()> {
    Box::new(move || {
        if !gate.deadline.passed(gate.clock.as_ref()) {
            *locked(&slot) = catch_unwind(AssertUnwindSafe(job)).map_err(|payload| broke(payload.as_ref()));
            let mut left = locked(&gate.left);
            *left = left.saturating_sub(1);
            drop(left);
            gate.changed.notify_all();
        }
    })
}

fn work(alive: &Alive, clock: &dyn Clock) {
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
            signal.nap(state, clock);
            continue;
        }
        let (bulk, epoch) = (state.bulk.clone(), state.epoch);
        drop(state);
        let stepped = bulk.iter().any(|chain| chain.step());
        drop(bulk);
        if stepped {
            continue;
        }
        let later = locked(&signal.state);
        signal.rest(later, clock, epoch);
    }
}
