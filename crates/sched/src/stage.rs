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
    weight: u64,
    room: u64,
    running: u32,
    tally: Tally,
    phase: Phase,
    since: Moment,
}

pub(crate) struct Stages<T>(Vec<Stage<T>>);

impl<T> Stages<T> {
    pub(crate) fn new(rooms: impl Iterator<Item = u64>, since: Moment) -> Self {
        let stage = |room| Stage {
            queue: VecDeque::new(),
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
            while let Some(next) = stage.queue.pop_front_if(|next| taken.is_empty() || fits(&taken, next)) {
                stage.weight -= next.1;
                taken.push(next);
            }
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
