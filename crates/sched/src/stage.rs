use std::collections::VecDeque;
use std::time::Duration;

use sift_core::time::Moment;

use crate::chain::{Fits, Tally};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Busy,
    Ready,
    Starved,
    Blocked,
}

struct Stage<T> {
    queue: VecDeque<(T, u64)>,
    /// Taken by leases: a lease starts at the oldest unit and goes on with those nearest its weight.
    leased: bool,
    weight: u64,
    room: u64,
    running: u32,
    tally: Tally,
    phase: Phase,
    since: Moment,
}

pub(crate) struct Stages<T>(Vec<Stage<T>>);

impl<T> Stages<T> {
    pub(crate) fn new(rooms: impl Iterator<Item = (u64, bool)>, since: Moment) -> Self {
        let stage = |(room, leased)| Stage {
            queue: VecDeque::new(),
            leased,
            weight: 0,
            room,
            running: 0,
            tally: Tally::default(),
            phase: Phase::Starved,
            since,
        };
        Self(rooms.map(stage).collect())
    }

    pub(crate) fn queue(&mut self, place: usize, units: Vec<(T, u64)>) {
        if let Some(stage) = self.0.get_mut(place) {
            stage.weight += units.iter().map(|(_, weight)| weight).sum::<u64>();
            stage.queue.extend(units);
        }
    }

    pub(crate) fn requeue(&mut self, place: usize, units: Vec<(T, u64)>) {
        let back = units.len();
        self.queue(place, units);
        for stage in self.0.iter_mut().skip(place).take(1) {
            stage.queue.rotate_right(back);
        }
    }

    pub(crate) fn full(&self, place: usize) -> bool {
        self.0.get(place).is_some_and(|stage| stage.weight >= stage.room)
    }

    pub(crate) fn ready(&self, place: usize) -> bool {
        self.0.get(place).is_some_and(|stage| !stage.queue.is_empty()) && !self.full(place + 1)
    }

    pub(crate) fn take(&mut self, place: usize, fits: Fits<'_, T>) -> Vec<(T, u64)> {
        let mut taken = Vec::new();
        for stage in self.0.iter_mut().skip(place).take(1) {
            if stage.leased {
                taken = nearest(&mut stage.queue, fits);
            } else {
                while let Some(next) = stage.queue.pop_front_if(|next| taken.is_empty() || fits(&taken, next)) {
                    taken.push(next);
                }
            }
            stage.weight -= taken.iter().map(|(_, weight)| weight).sum::<u64>();
            stage.running += u32::from(!taken.is_empty());
        }
        taken
    }

    pub(crate) fn ended(&mut self, place: usize, units: u64, spent: Duration) {
        for stage in self.0.iter_mut().skip(place).take(1) {
            stage.running -= 1;
            stage.tally.units += units;
            stage.tally.work += spent;
        }
    }

    pub(crate) fn settle(&mut self, now: Moment) {
        let blocked: Vec<bool> = (0..self.0.len()).map(|place| self.full(place + 1)).collect();
        for (stage, blocked) in self.0.iter_mut().zip(blocked) {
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

    pub(crate) fn idle(&self) -> bool {
        self.0.iter().all(|stage| stage.running == 0 && stage.queue.is_empty())
    }

    pub(crate) fn tallies(&self) -> Vec<Tally> {
        self.0.iter().map(|stage| stage.tally).collect()
    }
}

/// What a lease takes: the oldest unit, then the others by how near their weight is to its (the older first among
/// equals) while they fit. A batch of token rows costs its count times its longest row, so units of like weight waste
/// least; the oldest always leaves, so none waits for ever behind units nearer one another. The rest keep their order.
fn nearest<T>(queue: &mut VecDeque<(T, u64)>, fits: Fits<'_, T>) -> Vec<(T, u64)> {
    let anchor = queue.front().map_or(0, |(_, weight)| *weight);
    let mut held: Vec<Option<(T, u64)>> = queue.drain(..).map(Some).collect();
    let mut order: Vec<(u64, usize)> =
        held.iter().flatten().zip(0..).map(|((_, weight), age)| (weight.abs_diff(anchor), age)).collect();
    order.sort_unstable_by_key(|(distance, age)| (*age > 0, *distance, *age));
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
