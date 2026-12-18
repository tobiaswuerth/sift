use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use sift_core::held::{locked, waited};
use sift_core::num::wide;
use sift_core::time::{Clock, Moment};

use crate::pool::{Bulk, Signal};
use crate::stage::Stages;

pub type Run<T> = Box<dyn Fn(T, &mut Emit<T>) + Send + Sync>;

pub type Fits<'a, T> = &'a dyn Fn(&[(T, u64)], &(T, u64)) -> bool;

pub enum By<T> {
    Pool(Run<T>),
    Lease,
}

pub struct Spec<T> {
    pub name: &'static str,
    pub room: u64,
    pub by: By<T>,
}

pub struct Emit<T> {
    next: Vec<(T, u64)>,
    again: Vec<(T, u64)>,
    crowded: bool,
}

impl<T> Emit<T> {
    pub fn on(&mut self, item: T, weight: u64) {
        self.next.push((item, weight));
    }

    pub fn again(&mut self, item: T, weight: u64) {
        self.again.push((item, weight));
    }

    #[must_use]
    pub const fn crowded(&self) -> bool {
        self.crowded
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub units: u64,
    pub work: Duration,
    pub busy: Duration,
    pub ready: Duration,
    pub starved: Duration,
    pub blocked: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub name: &'static str,
    pub tally: Tally,
}

pub struct Chain<T> {
    specs: Vec<Spec<T>>,
    stages: Mutex<Stages<T>>,
    dry: Condvar,
    ready: Condvar,
    signal: Arc<Signal>,
    clock: Arc<dyn Clock>,
    halted: AtomicBool,
    /// Why a stage unwound, which halted the chain.
    broken: Mutex<Option<String>>,
}

impl<T: Send> Chain<T> {
    pub(crate) fn new(specs: Vec<Spec<T>>, signal: Arc<Signal>, clock: Arc<dyn Clock>) -> Self {
        let stages =
            Mutex::new(Stages::new(specs.iter().map(|spec| (spec.room, matches!(spec.by, By::Lease))), clock.now()));
        Self {
            specs,
            stages,
            dry: Condvar::new(),
            ready: Condvar::new(),
            signal,
            clock,
            halted: AtomicBool::new(false),
            broken: Mutex::new(None),
        }
    }

    pub fn feed(&self, place: usize, item: T, weight: u64) {
        let mut stages = locked(&self.stages);
        stages.queue(place, kept(&self.halted, vec![(item, weight)]));
        self.changed(stages);
    }

    pub fn halt(&self) {
        let mut stages = locked(&self.stages);
        self.halted.store(true, Ordering::SeqCst);
        for place in 0..self.specs.len() {
            if !stages.take(place, &|_, _| true).is_empty() {
                stages.ended(place, 0, Duration::ZERO);
            }
        }
        self.changed(stages);
    }

    /// Why a stage unwound, if one did: the chain was halted then.
    pub fn broken(&self) -> Option<String> {
        locked(&self.broken).clone()
    }

    pub fn wait_dry(&self, most: Duration) -> bool {
        let stages = locked(&self.stages);
        if stages.idle() {
            return true;
        }
        waited(&self.dry, stages, most).idle()
    }

    pub fn report(&self) -> Vec<Report> {
        let mut stages = locked(&self.stages);
        stages.settle(self.clock.now());
        self.specs.iter().zip(stages.tallies()).map(|(spec, tally)| Report { name: spec.name, tally }).collect()
    }

    #[must_use]
    pub fn lease(self: &Arc<Self>, place: usize, patience: Duration, fits: Fits<'_, T>) -> Option<Lease<T>> {
        let leased = self.specs.get(place).is_some_and(|spec| matches!(spec.by, By::Lease));
        let open = leased && !self.signal.paused();
        let mut stages = locked(&self.stages);
        if !(open && stages.ready(place)) {
            stages = waited(&self.ready, stages, patience);
        }
        if !(open && stages.ready(place)) {
            return None;
        }
        let units = stages.take(place, fits);
        let started = self.clock.now();
        stages.settle(started);
        drop(stages);
        Some(Lease { chain: Arc::clone(self), place, units, started })
    }

    fn taken(&self) -> Option<(usize, &Run<T>, T, bool)> {
        let mut stages = locked(&self.stages);
        let runs = self.specs.iter().enumerate().rev().filter_map(|(place, spec)| match &spec.by {
            By::Pool(run) => Some((place, run)),
            By::Lease => None,
        });
        let (place, run) = runs.into_iter().find(|(place, _)| stages.ready(*place))?;
        let crowded = stages.full(place);
        let (item, _) = stages.take(place, &|_, _| false).pop()?;
        stages.settle(self.clock.now());
        Some((place, run, item, crowded))
    }

    fn changed(&self, mut stages: MutexGuard<'_, Stages<T>>) {
        stages.settle(self.clock.now());
        if stages.idle() {
            self.dry.notify_all();
        }
        drop(stages);
        self.ready.notify_all();
        self.signal.stir();
    }

    fn returned(&self, place: usize, units: u64, emit: Emit<T>, spent: Duration) {
        let mut stages = locked(&self.stages);
        stages.queue(place, kept(&self.halted, emit.again));
        stages.queue(place + 1, kept(&self.halted, emit.next));
        stages.ended(place, units, spent);
        self.changed(stages);
    }
}

impl<T: Send> Bulk for Chain<T> {
    fn step(&self) -> bool {
        let Some((place, run, item, crowded)) = self.taken() else {
            return false;
        };
        let started = self.clock.now();
        let mut emit = Emit { next: Vec::new(), again: Vec::new(), crowded };
        // A stage that unwinds (a library's panic) halts the chain with its reason, rather than losing its unit and
        // the pool's thread and leaving the chain never dry.
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| run(item, &mut emit))) {
            locked(&self.broken).get_or_insert_with(|| said(payload.as_ref()));
            emit = Emit { next: Vec::new(), again: Vec::new(), crowded };
            self.halt();
        }
        self.returned(place, 1, emit, self.clock.now().since(started));
        true
    }
}

pub struct Lease<T: Send> {
    chain: Arc<Chain<T>>,
    place: usize,
    units: Vec<(T, u64)>,
    started: Moment,
}

impl<T: Send> Lease<T> {
    #[must_use]
    pub fn units(&self) -> &[(T, u64)] {
        &self.units
    }

    pub fn done(mut self, next: Vec<(T, u64)>) {
        let units = wide(std::mem::take(&mut self.units).len());
        let spent = self.chain.clock.now().since(self.started);
        self.chain.returned(self.place, units, Emit { next, again: Vec::new(), crowded: false }, spent);
    }
}

impl<T: Send> Drop for Lease<T> {
    fn drop(&mut self) {
        if !self.units.is_empty() {
            let mut stages = locked(&self.chain.stages);
            stages.requeue(self.place, kept(&self.chain.halted, std::mem::take(&mut self.units)));
            stages.ended(self.place, 0, Duration::ZERO);
            self.chain.changed(stages);
        }
    }
}

/// What a panic said, where it said it as text.
pub(crate) fn said(payload: &(dyn Any + Send)) -> String {
    let text = payload.downcast_ref::<&str>().map(|text| (*text).to_owned());
    text.or_else(|| payload.downcast_ref::<String>().cloned()).unwrap_or_else(|| "it gave no reason".to_owned())
}

/// The units given, or none once the chain is halted.
fn kept<T>(halted: &AtomicBool, units: Vec<(T, u64)>) -> Vec<(T, u64)> {
    if halted.load(Ordering::SeqCst) { Vec::new() } else { units }
}
