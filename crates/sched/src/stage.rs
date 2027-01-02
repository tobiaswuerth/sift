use std::collections::VecDeque;
use std::fmt;
use std::time::Duration;

use sift_core::time::Moment;

use crate::assorted::{AlikeRuns, Assorted};
use crate::tally::{Phase, Tally};

pub type Fits<'a, T> = &'a dyn Fn(&[Unit<T>], &Unit<T>) -> bool;

pub struct Leasing<'a, T> {
    pub fits: Fits<'a, T>,
    pub runs: Option<AlikeRuns<'a>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unit<T> {
    pub item: T,
    pub weight: u64,
}

pub(crate) const CLOSED: &str = "the pool closed before the work was done";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    Closed,
    Broke(String),
}

impl fmt::Display for Stop {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed => formatter.write_str(CLOSED),
            Self::Broke(why) => formatter.write_str(why),
        }
    }
}

pub(crate) struct Room {
    pub(crate) size: u64,
    pub(crate) leased: bool,
    pub(crate) holding: bool,
}

pub(crate) struct Spent {
    pub(crate) units: u64,
    pub(crate) weight: u64,
    pub(crate) time: Duration,
}

#[derive(Clone, Copy)]
pub(crate) enum Queueing {
    Behind,
    Ahead,
}

enum Queue<T> {
    Pool(VecDeque<Unit<T>>),
    Lease(Assorted<u64, Unit<T>>),
}

impl<T> Queue<T> {
    fn of(room: &Room) -> Self {
        if room.leased { Self::Lease(Assorted::default()) } else { Self::Pool(VecDeque::new()) }
    }

    fn is_empty(&self) -> bool {
        match self {
            Self::Pool(line) => line.is_empty(),
            Self::Lease(assorted) => assorted.is_empty(),
        }
    }

    fn clear(&mut self) {
        match self {
            Self::Pool(line) => line.clear(),
            Self::Lease(assorted) => assorted.clear(),
        }
    }

    fn add(&mut self, units: Vec<Unit<T>>, queueing: Queueing) {
        match (self, queueing) {
            (Self::Pool(line), _) => line.extend(units),
            (Self::Lease(assorted), Queueing::Behind) => {
                for unit in units {
                    assorted.add(unit.weight, unit);
                }
            }
            (Self::Lease(assorted), Queueing::Ahead) => {
                for unit in units.into_iter().rev() {
                    assorted.put_back(unit.weight, unit);
                }
            }
        }
    }

    fn take(&mut self, leasing: &Leasing<'_, T>, now: Moment) -> Vec<Unit<T>> {
        match (self, &leasing.runs) {
            (Self::Pool(line), _) => line.pop_front().into_iter().collect(),
            (Self::Lease(assorted), None) => assorted.take(leasing.fits),
            (Self::Lease(assorted), Some(runs)) => assorted.take_in_runs(leasing.fits, runs, now),
        }
    }
}

struct Stage<T> {
    queue: Queue<T>,
    holding: bool,
    weight: u64,
    room: u64,
    running: u32,
    tally: Tally,
    phase: Phase,
    since: Moment,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct NewsUnheard {
    pub(crate) roused: bool,
    pub(crate) ran_dry: bool,
}

pub(crate) struct Stages<T> {
    each: Vec<Stage<T>>,
    halted: bool,
    pub(crate) stopped: Option<Stop>,
    pub(crate) news: NewsUnheard,
}

impl<T> Stages<T> {
    pub(crate) fn new(rooms: impl Iterator<Item = Room>, since: Moment) -> Self {
        let stage = |room: Room| Stage {
            queue: Queue::of(&room),
            holding: room.holding,
            weight: 0,
            room: room.size,
            running: 0,
            tally: Tally::default(),
            phase: Phase::Starved,
            since,
        };
        Self { each: rooms.map(stage).collect(), halted: false, stopped: None, news: NewsUnheard::default() }
    }

    pub(crate) fn queue(&mut self, place: usize, units: Vec<Unit<T>>, queueing: Queueing) {
        if self.halted || units.is_empty() {
            return;
        }
        let Some(stage) = self.each.get_mut(place) else {
            let why = format!("a unit was fed to place {place}, where its chain has no stage");
            return self.halt(Some(Stop::Broke(why)));
        };
        stage.weight = stage.weight.saturating_add(weight(&units));
        stage.queue.add(units, queueing);
    }

    pub(crate) fn halt(&mut self, stop: Option<Stop>) {
        self.halted = true;
        self.stopped = self.stopped.take().or(stop);
        for stage in &mut self.each {
            stage.queue.clear();
        }
    }

    pub(crate) fn full(&self, place: usize) -> bool {
        self.each.get(place).is_some_and(|stage| stage.weight >= stage.room)
    }

    pub(crate) fn ready(&self, place: usize) -> bool {
        self.each.get(place).is_some_and(|stage| !stage.queue.is_empty()) && !self.full(place.saturating_add(1))
    }

    pub(crate) fn take(&mut self, place: usize, leasing: &Leasing<'_, T>, now: Moment) -> Vec<Unit<T>> {
        let Some(stage) = self.each.get_mut(place) else { return Vec::new() };
        let taken = stage.queue.take(leasing, now);
        if !stage.holding {
            stage.weight = stage.weight.saturating_sub(weight(&taken));
        }
        stage.running = stage.running.saturating_add(u32::from(!taken.is_empty()));
        taken
    }

    pub(crate) fn end(&mut self, place: usize, done: &Spent) {
        let Some(stage) = self.each.get_mut(place) else { return };
        stage.running = stage.running.saturating_sub(1);
        stage.tally.credit(done.units, done.time);
        if stage.holding {
            stage.weight = stage.weight.saturating_sub(done.weight);
        }
    }

    pub(crate) fn settle(&mut self, now: Moment) {
        let crowded: Vec<bool> = (0..self.each.len()).map(|place| self.full(place.saturating_add(1))).collect();
        for (stage, crowd) in self.each.iter_mut().zip(crowded) {
            stage.tally.spend(stage.phase, now.since(stage.since));
            stage.since = now;
            stage.phase = match (stage.running > 0, stage.queue.is_empty(), crowd) {
                (true, _, _) => Phase::Busy,
                (false, true, _) => Phase::Starved,
                (false, false, true) => Phase::Blocked,
                (false, false, false) => Phase::Ready,
            };
        }
    }

    pub(crate) fn idle(&self) -> bool {
        self.each.iter().all(|stage| stage.running == 0 && stage.queue.is_empty())
    }

    pub(crate) fn tallies(&self) -> Vec<Tally> {
        self.each.iter().map(|stage| stage.tally).collect()
    }
}

pub(crate) fn weight<T>(units: &[Unit<T>]) -> u64 {
    units.iter().fold(0, |total, unit| total.saturating_add(unit.weight))
}
