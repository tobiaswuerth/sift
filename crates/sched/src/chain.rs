use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::wide;
use sift_core::time::{Clock, Moment};

use crate::lanes::Lanes;
use crate::signal::{Bulk, Signal, said};
pub use crate::stage::{Fits, Unit};
use crate::stage::{Room, Spent, weight};
pub use crate::tally::Tally;

pub type Step<T> = Box<dyn Fn(T, &mut Emit<T>) + Send + Sync>;

pub enum By<T> {
    Pool(Step<T>),
    PoolHolding(Step<T>),
    Lease,
}

pub struct Spec<T> {
    pub name: &'static str,
    pub room: u64,
    pub by: By<T>,
}

pub struct Emit<T> {
    next: Vec<Unit<T>>,
    again: Vec<Unit<T>>,
    crowded: bool,
    rousing: bool,
}

impl<T> Emit<T> {
    pub fn on(&mut self, item: T, weight: u64) {
        self.next.push(Unit { item, weight });
    }

    pub fn again(&mut self, item: T, weight: u64) {
        self.again.push(Unit { item, weight });
    }

    pub const fn rouse(&mut self) {
        self.rousing = true;
    }

    #[must_use]
    pub const fn crowded(&self) -> bool {
        self.crowded
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageReport {
    pub name: &'static str,
    pub tally: Tally,
}

struct Taken<'a, T> {
    place: usize,
    run: &'a Step<T>,
    unit: Unit<T>,
    crowded: bool,
}

pub struct Chain<T> {
    specs: Vec<Spec<T>>,
    lanes: Lanes<T>,
    halted: AtomicBool,
    broken: Mutex<Option<String>>,
    grip: Weak<()>,
}

pub(crate) fn gripped<T>(chain: &Chain<T>) -> bool {
    chain.grip.strong_count() > 0
}

impl<T: Send> Chain<T> {
    pub(crate) fn new(specs: Vec<Spec<T>>, signal: Arc<Signal>, clock: Arc<dyn Clock>, grip: Weak<()>) -> Self {
        let rooms = specs.iter().map(|spec| Room {
            size: spec.room,
            leased: matches!(spec.by, By::Lease),
            holding: matches!(spec.by, By::PoolHolding(_)),
        });
        let lanes = Lanes::new(rooms, signal, clock);
        Self { specs, lanes, halted: AtomicBool::new(false), broken: Mutex::new(None), grip }
    }

    pub fn feed(&self, place: usize, item: T, weight: u64) {
        let mut stages = self.lanes.stages();
        stages.queue(place, kept(&self.halted, vec![Unit { item, weight }]));
        self.lanes.notify(stages);
    }

    pub fn halt(&self) {
        let mut stages = self.lanes.stages();
        self.halted.store(true, Ordering::SeqCst);
        for place in 0..self.specs.len() {
            let dropped = stages.take(place, &|_, _| true);
            if !dropped.is_empty() {
                stages.end(place, &Spent { units: 0, weight: weight(&dropped), time: Duration::ZERO });
            }
        }
        self.lanes.notify(stages);
    }

    pub fn broken(&self) -> Option<String> {
        locked(&self.broken).clone()
    }

    pub fn wait_dry(&self, most: Duration) -> bool {
        self.lanes.wait_dry(most)
    }

    pub fn report(&self) -> Vec<StageReport> {
        self.specs
            .iter()
            .zip(self.lanes.tallies())
            .map(|(spec, tally)| StageReport { name: spec.name, tally })
            .collect()
    }

    #[must_use]
    pub fn lease(self: &Arc<Self>, place: usize, patience: Duration, fits: Fits<'_, T>) -> Option<Lease<T>> {
        if !self.specs.get(place).is_some_and(|spec| matches!(spec.by, By::Lease)) {
            return None;
        }
        let open = !self.lanes.paused();
        let mut stages = self.lanes.stages();
        if !(open && stages.ready(place)) {
            stages = self.lanes.hold(stages, patience);
        }
        if !(open && stages.ready(place)) {
            return None;
        }
        let units = stages.take(place, fits);
        let started = self.lanes.now();
        stages.settle(started);
        drop(stages);
        Some(Lease { chain: Arc::clone(self), place, units, started })
    }

    fn taken(&self) -> Option<Taken<'_, T>> {
        let mut stages = self.lanes.stages();
        let runs = self.specs.iter().enumerate().rev().filter_map(|(place, spec)| match &spec.by {
            By::Pool(run) | By::PoolHolding(run) => Some((place, run)),
            By::Lease => None,
        });
        let (place, run) = runs.into_iter().find(|(place, _)| stages.ready(*place))?;
        let crowded = stages.full(place);
        let unit = stages.take(place, &|_, _| false).pop()?;
        stages.settle(self.lanes.now());
        Some(Taken { place, run, unit, crowded })
    }

    fn give_back(&self, place: usize, done: &Spent, emit: Emit<T>) {
        let mut stages = self.lanes.stages();
        stages.queue(place, kept(&self.halted, emit.again));
        stages.queue(place.saturating_add(1), kept(&self.halted, emit.next));
        stages.end(place, done);
        if emit.rousing {
            self.lanes.rouse();
        }
        self.lanes.notify(stages);
    }
}

pub fn dry<T>(chain: &Chain<T>) -> bool {
    chain.lanes.stages().idle()
}

impl<T: Send> Bulk for Chain<T> {
    fn step(&self) -> bool {
        let Some(Taken { place, run, unit: Unit { item, weight }, crowded }) = self.taken() else {
            return false;
        };
        let started = self.lanes.now();
        let mut emit = Emit { next: Vec::new(), again: Vec::new(), crowded, rousing: false };
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| run(item, &mut emit))) {
            locked(&self.broken).get_or_insert_with(|| said(payload.as_ref()));
            emit = Emit { next: Vec::new(), again: Vec::new(), crowded, rousing: false };
            self.halt();
        }
        self.give_back(place, &Spent { units: 1, weight, time: self.lanes.now().since(started) }, emit);
        true
    }
}

pub struct Lease<T: Send> {
    chain: Arc<Chain<T>>,
    place: usize,
    units: Vec<Unit<T>>,
    started: Moment,
}

impl<T: Send> Lease<T> {
    #[must_use]
    pub fn units(&self) -> &[Unit<T>] {
        &self.units
    }

    pub fn finish(mut self, next: Vec<Unit<T>>) {
        let units = std::mem::take(&mut self.units);
        let time = self.chain.lanes.now().since(self.started);
        let done = Spent { units: wide(units.len()), weight: weight(&units), time };
        self.chain.give_back(self.place, &done, Emit { next, again: Vec::new(), crowded: false, rousing: false });
    }
}

impl<T: Send> Drop for Lease<T> {
    fn drop(&mut self) {
        if !self.units.is_empty() {
            let done = Spent { units: 0, weight: weight(&self.units), time: Duration::ZERO };
            let mut stages = self.chain.lanes.stages();
            stages.requeue(self.place, kept(&self.chain.halted, std::mem::take(&mut self.units)));
            stages.end(self.place, &done);
            self.chain.lanes.notify(stages);
        }
    }
}

fn kept<T>(halted: &AtomicBool, units: Vec<Unit<T>>) -> Vec<Unit<T>> {
    if halted.load(Ordering::SeqCst) { Vec::new() } else { units }
}
