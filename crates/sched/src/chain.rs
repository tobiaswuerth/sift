use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Weak};
use std::time::Duration;

use sift_core::num::wide;
use sift_core::time::{Clock, Moment};

use crate::lanes::{self, Drawn, Handed, Lanes, Worked};
use crate::roster::{Bells, Bulk};
use crate::signal::{Signal, said};
pub use crate::stage::{Fits, Leasing, Stop, Unit};
use crate::stage::{Queueing, Room, Spent, weight};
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
    handed: Handed<T>,
    crowded: bool,
}

impl<T> Emit<T> {
    pub fn on(&mut self, item: T, weight: u64) {
        self.handed.next.push(Unit { item, weight });
    }

    pub fn again(&mut self, item: T, weight: u64) {
        self.handed.again.push(Unit { item, weight });
    }

    pub const fn rouse(&mut self) {
        self.handed.rousing = true;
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
    started: Moment,
}

pub struct Chain<T> {
    specs: Vec<Spec<T>>,
    lanes: Lanes<T>,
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
        Self { specs, lanes, grip }
    }

    pub fn feed(&self, place: usize, item: T, weight: u64) {
        let mut stages = self.lanes.stages();
        stages.queue(place, vec![Unit { item, weight }], Queueing::Behind);
        self.lanes.notify(stages);
    }

    pub fn halt(&self) {
        let mut stages = self.lanes.stages();
        stages.halt(None);
        self.lanes.notify(stages);
    }

    pub fn stopped(&self) -> Option<Stop> {
        self.lanes.stages().stopped.clone()
    }

    pub fn broken(&self) -> Option<String> {
        self.stopped().map(|stop| stop.to_string())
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
        leased(self, place, patience, &Leasing { fits, runs: None })
    }
}

#[must_use]
pub fn leased<T: Send>(
    chain: &Arc<Chain<T>>,
    place: usize,
    patience: Duration,
    leasing: &Leasing<'_, T>,
) -> Option<Lease<T>> {
    if !chain.specs.get(place).is_some_and(|spec| matches!(spec.by, By::Lease)) {
        return None;
    }
    let stages = chain.lanes.hold(place, patience)?;
    let Drawn { units, started, .. } = chain.lanes.draw(stages, place, leasing);
    Some(Lease { chain: Arc::clone(chain), place, units, started })
}

fn taken<T>(chain: &Chain<T>) -> Option<Taken<'_, T>> {
    let stages = chain.lanes.stages();
    let runs = chain.specs.iter().enumerate().rev().filter_map(|(place, spec)| match &spec.by {
        By::Pool(run) | By::PoolHolding(run) => Some((place, run)),
        By::Lease => None,
    });
    let (place, run) = runs.into_iter().find(|(place, _)| stages.ready(*place))?;
    let single = Leasing { fits: &|_, _| false, runs: None };
    let Drawn { mut units, crowded, started } = chain.lanes.draw(stages, place, &single);
    let unit = units.pop()?;
    Some(Taken { place, run, unit, crowded, started })
}

pub fn dry<T>(chain: &Chain<T>) -> bool {
    chain.lanes.stages().idle()
}

pub fn rouse<T>(chain: &Chain<T>) {
    lanes::rouse(&chain.lanes);
}

pub fn wait_roused<T>(chain: &Chain<T>, most: Duration) -> bool {
    lanes::wait_roused(&chain.lanes, most)
}

impl<T: Send> Bulk for Chain<T> {
    fn step(&self, serving: &dyn Fn()) -> bool {
        let Some(Taken { place, run, unit: Unit { item, weight }, crowded, started }) = taken(self) else {
            return false;
        };
        serving();
        let handed = Handed { next: Vec::new(), again: Vec::new(), rousing: false };
        let mut emit = Emit { handed, crowded };
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| run(item, &mut emit))) {
            self.lanes.break_off(Stop::Broke(said(payload.as_ref())));
        }
        self.lanes.give_back(place, &Worked { units: 1, weight, started }, emit.handed);
        true
    }

    fn bells(&self) -> &dyn Bells {
        &self.lanes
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
        let worked = Worked { units: wide(units.len()), weight: weight(&units), started: self.started };
        self.chain.lanes.give_back(self.place, &worked, Handed { next, again: Vec::new(), rousing: false });
    }
}

impl<T: Send> Drop for Lease<T> {
    fn drop(&mut self) {
        if !self.units.is_empty() {
            let done = Spent { units: 0, weight: weight(&self.units), time: Duration::ZERO };
            let mut stages = self.chain.lanes.stages();
            stages.queue(self.place, std::mem::take(&mut self.units), Queueing::Ahead);
            stages.end(self.place, &done);
            self.chain.lanes.notify(stages);
        }
    }
}
