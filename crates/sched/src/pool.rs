use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use sift_core::held::{locked, waited};
use sift_core::help::Helpers;
use sift_core::time::{Clock, Deadline};

use crate::chain::{Chain, Spec};
use crate::signal::{Alive, Bulk, Enrolled, Lull, Signal, said};
pub use crate::signal::{Job, Naps};
use crate::spare::Spare;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stuck {
    pub names: Vec<String>,
}

impl fmt::Display for Stuck {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "the worker threads did not end in time: {}", self.names.join(", "))
    }
}

impl std::error::Error for Stuck {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unended {
    pub after: Duration,
}

impl fmt::Display for Unended {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "a step of the work still ran {:?} after it was to end", self.after)
    }
}

impl std::error::Error for Unended {}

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
    closed: AtomicBool,
}

#[must_use]
pub fn cores() -> usize {
    thread::available_parallelism().map_or(1, usize::from)
}

impl Pool {
    pub fn start(threads: usize, clock: Arc<dyn Clock>) -> std::io::Result<Self> {
        Self::staffed(threads, clock, &detach)
    }

    pub fn staffed(threads: usize, clock: Arc<dyn Clock>, spawn: Spawn<'_>) -> std::io::Result<Self> {
        Self::paced(threads, clock, Naps::default(), spawn)
    }

    pub fn paced(threads: usize, clock: Arc<dyn Clock>, naps: Naps, spawn: Spawn<'_>) -> std::io::Result<Self> {
        let pool = Self { signal: Arc::new(Signal::new(naps)), clock, closed: AtomicBool::new(false) };
        for number in 0..threads {
            let name = format!("sift-pool-{number}");
            let alive = Alive::enter(&pool.signal, name.clone());
            let tick = Arc::clone(&pool.clock);
            spawn(name, Box::new(move || work(&alive, tick.as_ref())))?;
        }
        Ok(pool)
    }

    pub fn close(&self) -> Result<(), Stuck> {
        if self.closed.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        self.signal.stop();
        let names = self.signal.left(self.clock.as_ref());
        self.tidy();
        if names.is_empty() { Ok(()) } else { Err(Stuck { names }) }
    }

    fn tidy(&self) {
        let mut state = locked(&self.signal.state);
        state.bulk.clear();
        state.urgent.clear();
        let spare = std::mem::take(&mut state.spare);
        drop(state);
        drop(spare);
    }

    #[must_use]
    pub fn spare(&self) -> Arc<dyn Helpers> {
        Arc::new(Spare::of(Arc::clone(&self.signal), Arc::clone(&self.clock)))
    }

    #[must_use]
    pub fn chain<T: Send + 'static>(&self, specs: Vec<Spec<T>>) -> Arc<Chain<T>> {
        let chain = Arc::new(Chain::new(specs, Arc::clone(&self.signal), Arc::clone(&self.clock)));
        let bulk: Arc<dyn Bulk> = Arc::<Chain<T>>::clone(&chain);
        locked(&self.signal.state).bulk.push(Arc::new(Enrolled { chain: bulk }));
        chain
    }

    pub fn dismiss<T: Send + 'static>(&self, chain: &Arc<Chain<T>>) {
        let bulk: Arc<dyn Bulk> = Arc::<Chain<T>>::clone(chain);
        let enrolled = locked(&self.signal.state).dismissed(&bulk);
        drop(enrolled);
    }

    pub fn release<T: Send + 'static>(&self, chain: &Arc<Chain<T>>) -> Result<(), Unended> {
        let bulk: Arc<dyn Bulk> = Arc::<Chain<T>>::clone(chain);
        let naps = self.signal.naps();
        let mut state = locked(&self.signal.state);
        let Some(enrolled) = state.dismissed(&bulk) else { return Ok(()) };
        let mut lull = Lull::of(naps, self.clock.as_ref());
        while Arc::strong_count(&enrolled) > 1 {
            if lull.spent() {
                return Err(Unended { after: naps.patience });
            }
            state = lull.nap(&self.signal.wake, state);
        }
        Ok(())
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
        for priority in waiting {
            let own = locked(&self.signal.state).urgent.remove(&priority);
            if let Some(job) = own.filter(|_| !deadline.passed(self.clock.as_ref())) {
                job();
            }
        }
        let mut held = locked(&gate.left);
        while *held > 0 && !deadline.passed(self.clock.as_ref()) {
            held = waited(&gate.changed, held, deadline.left(self.clock.as_ref()).min(self.signal.naps().idle));
        }
        drop(held);
        let done = slots.iter().map(|slot| std::mem::replace(&mut *locked(slot), Err(Lost::Late))).collect();
        let mut ending = locked(&self.signal.state);
        ending.living = ending.living.saturating_sub(1);
        drop(ending);
        self.signal.stir();
        done
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        self.signal.stop();
        self.tidy();
    }
}

pub struct Alongside<T, R> {
    pub jobs: Vec<Result<T, Lost>>,
    pub main: R,
}

#[must_use]
pub fn broke(payload: &(dyn std::any::Any + Send)) -> Lost {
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
    started(name.to_owned(), run)
}

pub fn detach(name: String, work: Task) -> std::io::Result<()> {
    started(name, work).map(|_running| ())
}

fn started(name: String, run: impl FnOnce() + Send + 'static) -> std::io::Result<Joined> {
    if name.contains('\0') {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "a thread name cannot hold a null byte"));
    }
    thread::Builder::new().name(name).spawn(run)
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
        let epoch = state.epoch;
        drop(state);
        if stepped(signal) {
            continue;
        }
        let mut later = locked(&signal.state);
        if let Some(spared) = later.spare.pop_front() {
            drop(later);
            (spared.stint)();
            continue;
        }
        signal.rest(later, clock, epoch);
    }
}

fn stepped(signal: &Signal) -> bool {
    let enrolled = (0..).map_while(|place| locked(&signal.state).bulk.get(place).cloned());
    enrolled.into_iter().any(|enrolled| enrolled.chain.step())
}
