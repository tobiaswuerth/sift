use std::collections::VecDeque;
use std::time::Duration;

use sift_core::time::Moment;

use crate::tally::{Phase, Tally};

pub type Fits<'a, T> = &'a dyn Fn(&[Unit<T>], &Unit<T>) -> bool;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unit<T> {
    pub item: T,
    pub weight: u64,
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

struct Stage<T> {
    queue: VecDeque<Unit<T>>,
    leased: bool,
    holding: bool,
    weight: u64,
    room: u64,
    running: u32,
    tally: Tally,
    phase: Phase,
    since: Moment,
}

pub(crate) struct Stages<T>(Vec<Stage<T>>);

impl<T> Stages<T> {
    pub(crate) fn new(rooms: impl Iterator<Item = Room>, since: Moment) -> Self {
        let stage = |room: Room| Stage {
            queue: VecDeque::new(),
            leased: room.leased,
            holding: room.holding,
            weight: 0,
            room: room.size,
            running: 0,
            tally: Tally::default(),
            phase: Phase::Starved,
            since,
        };
        Self(rooms.map(stage).collect())
    }

    pub(crate) fn queue(&mut self, place: usize, units: Vec<Unit<T>>) {
        if let Some(stage) = self.0.get_mut(place) {
            stage.weight = stage.weight.saturating_add(weight(&units));
            stage.queue.extend(units);
        }
    }

    pub(crate) fn requeue(&mut self, place: usize, units: Vec<Unit<T>>) {
        let back = units.len();
        self.queue(place, units);
        let Some(stage) = self.0.get_mut(place) else { return };
        stage.queue.rotate_right(back);
    }

    pub(crate) fn full(&self, place: usize) -> bool {
        self.0.get(place).is_some_and(|stage| stage.weight >= stage.room)
    }

    pub(crate) fn ready(&self, place: usize) -> bool {
        self.0.get(place).is_some_and(|stage| !stage.queue.is_empty()) && !self.full(place.saturating_add(1))
    }

    pub(crate) fn take(&mut self, place: usize, fits: Fits<'_, T>) -> Vec<Unit<T>> {
        let Some(stage) = self.0.get_mut(place) else { return Vec::new() };
        let taken = if stage.leased { nearest(&mut stage.queue, fits) } else { leading(&mut stage.queue, fits) };
        if !stage.holding {
            stage.weight = stage.weight.saturating_sub(weight(&taken));
        }
        stage.running = stage.running.saturating_add(u32::from(!taken.is_empty()));
        taken
    }

    pub(crate) fn end(&mut self, place: usize, done: &Spent) {
        let Some(stage) = self.0.get_mut(place) else { return };
        stage.running = stage.running.saturating_sub(1);
        stage.tally.credit(done.units, done.time);
        if stage.holding {
            stage.weight = stage.weight.saturating_sub(done.weight);
        }
    }

    pub(crate) fn settle(&mut self, now: Moment) {
        let crowded: Vec<bool> = (0..self.0.len()).map(|place| self.full(place.saturating_add(1))).collect();
        for (stage, crowd) in self.0.iter_mut().zip(crowded) {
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
        self.0.iter().all(|stage| stage.running == 0 && stage.queue.is_empty())
    }

    pub(crate) fn tallies(&self) -> Vec<Tally> {
        self.0.iter().map(|stage| stage.tally).collect()
    }
}

pub(crate) fn weight<T>(units: &[Unit<T>]) -> u64 {
    units.iter().fold(0, |total, unit| total.saturating_add(unit.weight))
}

fn leading<T>(queue: &mut VecDeque<Unit<T>>, fits: Fits<'_, T>) -> Vec<Unit<T>> {
    let mut taken = Vec::new();
    while let Some(next) = queue.pop_front_if(|next| taken.is_empty() || fits(&taken, next)) {
        taken.push(next);
    }
    taken
}

fn nearest<T>(queue: &mut VecDeque<Unit<T>>, fits: Fits<'_, T>) -> Vec<Unit<T>> {
    let anchor = queue.front().map_or(0, |unit| unit.weight);
    let mut held: Vec<Option<Unit<T>>> = queue.drain(..).map(Some).collect();
    let mut order: Vec<(u64, usize)> =
        held.iter().flatten().zip(0..).map(|(unit, age)| (unit.weight.abs_diff(anchor), age)).collect();
    order.sort_unstable_by_key(|(distance, age)| (*distance, *age));
    let mut taken = Vec::new();
    for (_, age) in order {
        let Some(slot) = held.get_mut(age) else { break };
        if !slot.as_ref().is_some_and(|next| taken.is_empty() || fits(&taken, next)) {
            break;
        }
        taken.extend(slot.take());
    }
    queue.extend(held.into_iter().flatten());
    taken
}
