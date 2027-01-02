use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use sift_core::held::{locked, waited};
use sift_core::help::Helpers;
use sift_core::time::Clock;

use crate::chain::{Chain, Spec, gripped};
use crate::roster::{Bulk, Enrolled, Visited};
use crate::signal::{Alive, Living, Signal, let_go, said};
pub use crate::signal::{Job, Naps};
use crate::spare::Spare;
use crate::stage::{CLOSED, Stop};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lost {
    Broke(String),
}

impl fmt::Display for Lost {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self::Broke(why) = self;
        write!(formatter, "the work broke off: {why}")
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

type UrgentSlot<T> = Arc<Mutex<Result<T, Lost>>>;

struct Gate {
    left: Mutex<usize>,
    changed: Condvar,
}

impl Gate {
    const fn new(left: usize) -> Self {
        Self { left: Mutex::new(left), changed: Condvar::new() }
    }
}

pub struct Pool {
    signal: Arc<Signal>,
    clock: Arc<dyn Clock>,
    closed: OnceLock<Result<(), Stuck>>,
    threads: usize,
}

#[must_use]
pub const fn threads(pool: &Pool) -> usize {
    pool.threads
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
        let pool = Self { signal: Arc::new(Signal::new(naps)), clock, closed: OnceLock::new(), threads };
        for number in 0..threads {
            let name = format!("sift-pool-{number}");
            let alive = Alive::enter(&pool.signal, name.clone());
            let tick = Arc::clone(&pool.clock);
            spawn(name, Box::new(move || work(&alive, tick.as_ref())))?;
        }
        Ok(pool)
    }

    pub fn close(&self) -> Result<(), Stuck> {
        let ended = self.closed.get_or_init(|| {
            self.signal.stop();
            let names = self.signal.left();
            self.tidy();
            if names.is_empty() { Ok(()) } else { Err(Stuck { names }) }
        });
        ended.clone()
    }

    fn tidy(&self) {
        let mut state = locked(&self.signal.state);
        let chains = state.bulk.dissolved();
        let spare = std::mem::take(&mut state.spare);
        drop(state);
        drop(spare);
        for chain in &chains {
            chain.bells().break_off(Stop::Closed);
        }
        drop(chains);
    }

    #[must_use]
    pub fn spare(&self) -> Arc<dyn Helpers> {
        Arc::new(Spare::of(Arc::clone(&self.signal), Arc::clone(&self.clock)))
    }

    #[must_use]
    pub fn chain<T: Send + 'static>(&self, specs: Vec<Spec<T>>) -> Arc<Chain<T>> {
        let grip = Arc::new(());
        let (signal, clock) = (Arc::clone(&self.signal), Arc::clone(&self.clock));
        let chain = Arc::new(Chain::new(specs, signal, clock, Arc::downgrade(&grip)));
        let bulk: Arc<dyn Bulk> = Arc::<Chain<T>>::clone(&chain);
        let mut state = locked(&self.signal.state);
        if state.stopping {
            drop(state);
            bulk.bells().break_off(Stop::Closed);
        } else {
            state.bulk.enrol(Enrolled { chain: bulk, grip });
        }
        chain
    }

    pub fn dismiss<T: Send + 'static>(&self, chain: &Arc<Chain<T>>) {
        let bulk: Arc<dyn Bulk> = Arc::<Chain<T>>::clone(chain);
        let enrolled = locked(&self.signal.state).bulk.dismissed(&bulk);
        drop(enrolled);
        self.signal.stir();
    }

    pub fn release<T: Send + 'static>(&self, chain: &Arc<Chain<T>>) -> Result<(), Unended> {
        self.dismiss(chain);
        let state = self.signal.outwaited(&self.signal.wake, |_state| gripped(chain));
        let stepping = gripped(chain);
        drop(state);
        if stepping { Err(Unended { after: self.signal.naps().patience }) } else { Ok(()) }
    }

    #[must_use]
    pub fn urgent<T: Send + 'static>(&self, jobs: Vec<Job<T>>) -> Vec<Result<T, Lost>> {
        let undone = || Err(Lost::Broke(CLOSED.to_owned()));
        let slots: Vec<UrgentSlot<T>> = jobs.iter().map(|_| Arc::new(Mutex::new(undone()))).collect();
        let gate = Arc::new(Gate::new(jobs.len()));
        let living = Living::enter(&self.signal);
        let mut state = locked(&self.signal.state);
        let mut waiting = Vec::new();
        for (job, slot) in jobs.into_iter().zip(&slots) {
            let priority = state.priority();
            let run = runner(job, Arc::clone(slot), Arc::clone(&gate));
            state.urgent.insert(priority, run);
            waiting.push(priority);
        }
        drop(state);
        self.signal.stir();
        for priority in waiting {
            let own = locked(&self.signal.state).urgent.remove(&priority);
            if let Some(job) = own {
                job();
            }
        }
        let mut held = locked(&gate.left);
        while *held > 0 {
            held = waited(&gate.changed, held, self.signal.naps().idle);
        }
        drop(held);
        let done = slots.iter().map(|slot| std::mem::replace(&mut *locked(slot), undone())).collect();
        drop(living);
        done
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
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

pub fn unbroken<T>(work: impl FnOnce() -> T) -> Result<T, Lost> {
    catch_unwind(AssertUnwindSafe(work)).map_err(|payload| broke(payload.as_ref()))
}

pub fn alongside<T: Send, R>(
    name: &str,
    jobs: Vec<impl FnOnce() -> T + Send>,
    main: impl FnOnce(Option<&Lost>) -> R,
) -> Alongside<T, R> {
    let unstarted = |error: std::io::Error| Lost::Broke(format!("no thread could be started for it: {error}"));
    thread::scope(|scope| {
        let start = |job| named(name.to_owned())?.spawn_scoped(scope, job);
        let begun: Vec<_> = jobs.into_iter().map(|job| start(job).map_err(unstarted)).collect();
        let kept = main(begun.iter().find_map(|one| one.as_ref().err()));
        let ended = begun.into_iter().map(|one| one?.join().map_err(|payload| broke(payload.as_ref())));
        Alongside { jobs: ended.collect(), main: kept }
    })
}

pub struct Crew<'a, H> {
    pub first: &'a mut H,
    pub beside: &'a mut [H],
}

pub fn shared_out<H: Send, W: Send, R: Send>(
    name: &str,
    hands: Crew<'_, H>,
    work: Vec<W>,
    run: impl Fn(&mut H, W) -> R + Sync,
) -> Result<Vec<R>, Lost> {
    let Crew { first, beside } = hands;
    let waiting = Mutex::new(work.into_iter().enumerate());
    let taken = || locked(&waiting).next();
    let served = |hand: &mut H| {
        let mut done = Vec::new();
        while let Some((place, one)) = taken() {
            done.push((place, run(hand, one)));
        }
        done
    };
    let jobs = beside.iter_mut().map(|hand| || served(hand)).collect();
    let Alongside { jobs, main } = alongside(name, jobs, |_unstarted| unbroken(|| served(first)));
    let mut told = main?;
    for job in jobs {
        told.extend(job?);
    }
    told.sort_by_key(|(place, _)| *place);
    Ok(told.into_iter().map(|(_, made)| made).collect())
}

pub type Joined = JoinHandle<()>;

pub fn spawned(name: &str, run: impl FnOnce() + Send + 'static) -> std::io::Result<Joined> {
    started(name.to_owned(), run)
}

pub fn detach(name: String, work: Task) -> std::io::Result<()> {
    started(name, work).map(|_running| ())
}

fn started(name: String, run: impl FnOnce() + Send + 'static) -> std::io::Result<Joined> {
    named(name)?.spawn(run)
}

fn named(name: String) -> std::io::Result<thread::Builder> {
    if name.contains('\0') {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "a thread name cannot hold a null byte"));
    }
    Ok(thread::Builder::new().name(name))
}

struct Finished {
    gate: Arc<Gate>,
}

impl Drop for Finished {
    fn drop(&mut self) {
        let mut left = locked(&self.gate.left);
        *left = left.saturating_sub(1);
        drop(left);
        self.gate.changed.notify_all();
    }
}

fn runner<T: Send + 'static>(job: Job<T>, slot: UrgentSlot<T>, gate: Arc<Gate>) -> Job<()> {
    Box::new(move || {
        let finished = Finished { gate };
        *locked(&slot) = unbroken(job);
        drop(finished);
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
        let spared = if later.living == 0 { later.spare.pop_front() } else { None };
        if let Some(spared) = spared {
            drop(later);
            (spared.stint)();
            continue;
        }
        signal.rest(later, clock, epoch);
    }
}

fn stepped(signal: &Signal) -> bool {
    let mut looked = Vec::new();
    let following = || {
        let entered = locked(&signal.state).bulk.enter(&looked)?;
        looked.push(entered.number);
        Some(entered)
    };
    std::iter::from_fn(following).any(|Visited { number, enrolled }| {
        let worked = enrolled.chain.step(&|| locked(&signal.state).bulk.serve(number));
        locked(&signal.state).bulk.leave(number);
        let_go(signal, enrolled);
        worked
    })
}
