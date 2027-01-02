use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::{Clock, Deadline, Moment};

use crate::roster::Bells;
use crate::signal::Signal;
use crate::stage::{Leasing, NewsUnheard, Queueing, Room, Spent, Stages, Stop, Unit};
use crate::tally::Tally;

pub(crate) struct Drawn<T> {
    pub(crate) units: Vec<Unit<T>>,
    pub(crate) crowded: bool,
    pub(crate) started: Moment,
}

pub(crate) struct Worked {
    pub(crate) units: u64,
    pub(crate) weight: u64,
    pub(crate) started: Moment,
}

pub(crate) struct Handed<T> {
    pub(crate) next: Vec<Unit<T>>,
    pub(crate) again: Vec<Unit<T>>,
    pub(crate) rousing: bool,
}

pub(crate) struct Lanes<T> {
    stages: Mutex<Stages<T>>,
    dry: Condvar,
    ready: Condvar,
    signal: Arc<Signal>,
    clock: Arc<dyn Clock>,
}

impl<T> Lanes<T> {
    pub(crate) fn new(rooms: impl Iterator<Item = Room>, signal: Arc<Signal>, clock: Arc<dyn Clock>) -> Self {
        let stages = Mutex::new(Stages::new(rooms, clock.now()));
        Self { stages, dry: Condvar::new(), ready: Condvar::new(), signal, clock }
    }

    pub(crate) fn stages(&self) -> MutexGuard<'_, Stages<T>> {
        locked(&self.stages)
    }

    pub(crate) fn hold(&self, place: usize, patience: Duration) -> Option<MutexGuard<'_, Stages<T>>> {
        let deadline = Deadline::within(self.clock.as_ref(), patience);
        let mut open = false;
        let pending = |stages: &mut Stages<T>| {
            open = stages.ready(place) && !self.signal.paused();
            !open && !deadline.passed(self.clock.as_ref())
        };
        let stages = awaited(&self.ready, self.stages(), patience, pending);
        open.then_some(stages)
    }

    pub(crate) fn notify(&self, mut stages: MutexGuard<'_, Stages<T>>) {
        stages.settle(self.clock.now());
        stages.news.ran_dry |= stages.idle();
        if stages.idle() || told(&stages) {
            self.dry.notify_all();
        }
        drop(stages);
        self.ready.notify_all();
        self.signal.stir();
    }

    pub(crate) fn draw(
        &self,
        mut stages: MutexGuard<'_, Stages<T>>,
        place: usize,
        leasing: &Leasing<'_, T>,
    ) -> Drawn<T> {
        let (crowded, started) = (stages.full(place), self.clock.now());
        let units = stages.take(place, leasing, started);
        stages.settle(started);
        let eased = crowded && !stages.full(place);
        drop(stages);
        if eased {
            self.ready.notify_all();
            self.signal.stir();
        }
        Drawn { units, crowded, started }
    }

    pub(crate) fn give_back(&self, place: usize, worked: &Worked, handed: Handed<T>) {
        let time = self.clock.now().since(worked.started);
        let mut stages = self.stages();
        stages.queue(place, handed.again, Queueing::Behind);
        stages.queue(place.saturating_add(1), handed.next, Queueing::Behind);
        stages.end(place, &Spent { units: worked.units, weight: worked.weight, time });
        stages.news.roused |= handed.rousing;
        self.notify(stages);
    }

    pub(crate) fn wait_dry(&self, most: Duration) -> bool {
        let mut stages = waited(self, most, |stages| stages.idle() || told(stages));
        stages.news = NewsUnheard::default();
        stages.idle()
    }

    pub(crate) fn tallies(&self) -> Vec<Tally> {
        let mut stages = self.stages();
        stages.settle(self.clock.now());
        stages.tallies()
    }
}

const fn told<T>(stages: &Stages<T>) -> bool {
    stages.news.roused || stages.stopped.is_some()
}

fn waited<T>(lanes: &Lanes<T>, most: Duration, over: impl Fn(&Stages<T>) -> bool) -> MutexGuard<'_, Stages<T>> {
    let (clock, deadline) = (lanes.clock.as_ref(), Deadline::within(lanes.clock.as_ref(), most));
    awaited(&lanes.dry, lanes.stages(), most, |stages| !over(stages) && !deadline.passed(clock))
}

pub(crate) fn wait_roused<T>(lanes: &Lanes<T>, most: Duration) -> bool {
    let mut stages = waited(lanes, most, |stages| stages.news.ran_dry || told(stages));
    let roused = stages.news.ran_dry || told(&stages);
    stages.news = NewsUnheard::default();
    drop(stages);
    roused
}

pub(crate) fn rouse<T>(lanes: &Lanes<T>) {
    lanes.stages().news.roused = true;
    lanes.dry.notify_all();
}

impl<T> Bells for Lanes<T> {
    fn wake(&self) {
        let stages = self.stages();
        self.ready.notify_all();
        drop(stages);
    }

    fn break_off(&self, stop: Stop) {
        let mut stages = self.stages();
        stages.halt(Some(stop));
        self.notify(stages);
    }
}
