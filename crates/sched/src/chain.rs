use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::wide;
use sift_core::time::{Clock, Moment};

use crate::lanes::Lanes;
use crate::signal::{Bulk, Signal};
use crate::stage::Room;
pub use crate::stage::{Fits, Unit};
pub use crate::tally::Tally;

pub type Step<T> = Box<dyn Fn(T, &mut Emit<T>) + Send + Sync>;

pub enum By<T> {
    Pool(Step<T>),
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
}

impl<T> Emit<T> {
    pub fn on(&mut self, item: T, weight: u64) {
        self.next.push(Unit { item, weight });
    }

    pub fn again(&mut self, item: T, weight: u64) {
        self.again.push(Unit { item, weight });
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
    item: T,
    crowded: bool,
}

pub struct Chain<T> {
    specs: Vec<Spec<T>>,
    lanes: Lanes<T>,
    halted: AtomicBool,
    broken: Mutex<Option<String>>,
}

impl<T: Send> Chain<T> {
    pub(crate) fn new(specs: Vec<Spec<T>>, signal: Arc<Signal>, clock: Arc<dyn Clock>) -> Self {
        let rooms = specs.iter().map(|spec| Room { size: spec.room, leased: matches!(spec.by, By::Lease) });
        let lanes = Lanes::new(rooms, signal, clock);
        Self { specs, lanes, halted: AtomicBool::new(false), broken: Mutex::new(None) }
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
            if !stages.take(place, &|_, _| true).is_empty() {
                stages.end(place, 0, Duration::ZERO);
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
            By::Pool(run) => Some((place, run)),
            By::Lease => None,
        });
        let (place, run) = runs.into_iter().find(|(place, _)| stages.ready(*place))?;
        let crowded = stages.full(place);
        let item = stages.take(place, &|_, _| false).pop()?.item;
        stages.settle(self.lanes.now());
        Some(Taken { place, run, item, crowded })
    }

    fn give_back(&self, place: usize, units: u64, emit: Emit<T>, spent: Duration) {
        let mut stages = self.lanes.stages();
        stages.queue(place, kept(&self.halted, emit.again));
        stages.queue(place.saturating_add(1), kept(&self.halted, emit.next));
        stages.end(place, units, spent);
        self.lanes.notify(stages);
    }
}

impl<T: Send> Bulk for Chain<T> {
    fn step(&self) -> bool {
        let Some(Taken { place, run, item, crowded }) = self.taken() else {
            return false;
        };
        let started = self.lanes.now();
        let mut emit = Emit { next: Vec::new(), again: Vec::new(), crowded };
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| run(item, &mut emit))) {
            locked(&self.broken).get_or_insert_with(|| said(payload.as_ref()));
            emit = Emit { next: Vec::new(), again: Vec::new(), crowded };
            self.halt();
        }
        self.give_back(place, 1, emit, self.lanes.now().since(started));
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
        let units = wide(std::mem::take(&mut self.units).len());
        let spent = self.chain.lanes.now().since(self.started);
        self.chain.give_back(self.place, units, Emit { next, again: Vec::new(), crowded: false }, spent);
    }
}

impl<T: Send> Drop for Lease<T> {
    fn drop(&mut self) {
        if !self.units.is_empty() {
            let mut stages = self.chain.lanes.stages();
            stages.requeue(self.place, kept(&self.chain.halted, std::mem::take(&mut self.units)));
            stages.end(self.place, 0, Duration::ZERO);
            self.chain.lanes.notify(stages);
        }
    }
}

fn said(payload: &(dyn Any + Send)) -> String {
    let text = payload.downcast_ref::<&str>().map(|text| (*text).to_owned());
    text.or_else(|| payload.downcast_ref::<String>().cloned()).unwrap_or_else(|| "it gave no reason".to_owned())
}

fn kept<T>(halted: &AtomicBool, units: Vec<Unit<T>>) -> Vec<Unit<T>> {
    if halted.load(Ordering::SeqCst) { Vec::new() } else { units }
}
