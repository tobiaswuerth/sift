use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{locked, waited};
use sift_core::time::{Clock, Moment};

use crate::pool::{Bulk, Signal};

pub type Run<T> = Box<dyn Fn(T, &mut Emit<T>) + Send + Sync>;

pub struct Spec<T> {
    pub name: &'static str,
    pub room: u64,
    pub run: Run<T>,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Busy,
    Ready,
    Starved,
    Blocked,
}

struct Stage<T> {
    queue: VecDeque<(T, u64)>,
    weight: u64,
    running: u32,
    tally: Tally,
    phase: Phase,
    since: Moment,
}

pub struct Chain<T> {
    specs: Vec<Spec<T>>,
    stages: Mutex<Vec<Stage<T>>>,
    dry: Condvar,
    signal: Arc<Signal>,
    clock: Arc<dyn Clock>,
}

impl<T: Send> Chain<T> {
    pub(crate) fn new(specs: Vec<Spec<T>>, signal: Arc<Signal>, clock: Arc<dyn Clock>) -> Self {
        let since = clock.now();
        let stage = |_| Stage {
            queue: VecDeque::new(),
            weight: 0,
            running: 0,
            tally: Tally::default(),
            phase: Phase::Starved,
            since,
        };
        let stages = Mutex::new(specs.iter().map(stage).collect());
        Self { specs, stages, dry: Condvar::new(), signal, clock }
    }

    pub fn feed(&self, place: usize, item: T, weight: u64) {
        let mut stages = locked(&self.stages);
        if let Some(stage) = stages.get_mut(place) {
            stage.queue.push_back((item, weight));
            stage.weight += weight;
        }
        self.settle(&mut stages);
        drop(stages);
        self.signal.stir();
    }

    pub fn wait_dry(&self, most: Duration) -> bool {
        let stages = locked(&self.stages);
        if idle(&stages) {
            return true;
        }
        idle(&waited(&self.dry, stages, most))
    }

    pub fn report(&self) -> Vec<Report> {
        let mut stages = locked(&self.stages);
        self.settle(&mut stages);
        let tallies = stages.iter().map(|stage| stage.tally);
        self.specs.iter().zip(tallies).map(|(spec, tally)| Report { name: spec.name, tally }).collect()
    }

    fn full(&self, stages: &[Stage<T>], place: usize) -> bool {
        let stage = stages.get(place).zip(self.specs.get(place));
        stage.is_some_and(|(stage, spec)| stage.weight >= spec.room)
    }

    fn settle(&self, stages: &mut [Stage<T>]) {
        let now = self.clock.now();
        let blocked: Vec<bool> = (0..stages.len()).map(|place| self.full(stages, place + 1)).collect();
        for (stage, blocked) in stages.iter_mut().zip(blocked) {
            let spent = now.since(stage.since);
            match stage.phase {
                Phase::Busy => stage.tally.busy += spent,
                Phase::Ready => stage.tally.ready += spent,
                Phase::Starved => stage.tally.starved += spent,
                Phase::Blocked => stage.tally.blocked += spent,
            }
            stage.since = now;
            stage.phase = match (stage.running > 0, stage.queue.is_empty(), blocked) {
                (true, _, _) => Phase::Busy,
                (false, true, _) => Phase::Starved,
                (false, false, true) => Phase::Blocked,
                (false, false, false) => Phase::Ready,
            };
        }
    }

    fn taken(&self) -> Option<(usize, &Spec<T>, T, bool)> {
        let mut stages = locked(&self.stages);
        let ready = |place: &usize| {
            stages.get(*place).is_some_and(|stage| !stage.queue.is_empty()) && !self.full(&stages, place + 1)
        };
        let place = (0..stages.len()).rev().find(ready)?;
        let crowded = self.full(&stages, place);
        let stage = stages.get_mut(place)?;
        let (item, weight) = stage.queue.pop_front()?;
        stage.weight -= weight;
        stage.running += 1;
        self.settle(&mut stages);
        Some((place, self.specs.get(place)?, item, crowded))
    }

    fn returned(&self, place: usize, emit: Emit<T>, started: Moment) {
        let mut stages = locked(&self.stages);
        let spent = self.clock.now().since(started);
        let mut queued = [Some(emit.again), Some(emit.next)].into_iter();
        for stage in stages.iter_mut().skip(place).take(2) {
            let more = queued.next().flatten().unwrap_or_default();
            stage.weight += more.iter().map(|(_, weight)| weight).sum::<u64>();
            stage.queue.extend(more);
        }
        for stage in stages.iter_mut().skip(place).take(1) {
            stage.running -= 1;
            stage.tally.units += 1;
            stage.tally.work += spent;
        }
        self.settle(&mut stages);
        if idle(&stages) {
            self.dry.notify_all();
        }
        drop(stages);
        self.signal.stir();
    }
}

fn idle<T>(stages: &[Stage<T>]) -> bool {
    stages.iter().all(|stage| stage.running == 0 && stage.queue.is_empty())
}

impl<T: Send> Bulk for Chain<T> {
    fn step(&self) -> bool {
        let Some((place, spec, item, crowded)) = self.taken() else {
            return false;
        };
        let started = self.clock.now();
        let mut emit = Emit { next: Vec::new(), again: Vec::new(), crowded };
        (spec.run)(item, &mut emit);
        self.returned(place, emit, started);
        true
    }
}
