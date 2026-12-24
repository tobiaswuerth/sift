use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use sift_core::held::{awaited, locked, waited};
use sift_core::time::{Clock, Moment};

use crate::signal::Signal;
use crate::stage::{Fits, Room, Stages, Unit};
use crate::tally::Tally;

pub(crate) struct Drawn<T> {
    pub(crate) units: Vec<Unit<T>>,
    pub(crate) crowded: bool,
    pub(crate) started: Moment,
}

pub(crate) struct Lanes<T> {
    stages: Mutex<Stages<T>>,
    dry: Condvar,
    roused: AtomicBool,
    ready: Condvar,
    signal: Arc<Signal>,
    clock: Arc<dyn Clock>,
}

impl<T> Lanes<T> {
    pub(crate) fn new(rooms: impl Iterator<Item = Room>, signal: Arc<Signal>, clock: Arc<dyn Clock>) -> Self {
        let stages = Mutex::new(Stages::new(rooms, clock.now()));
        Self { stages, dry: Condvar::new(), roused: AtomicBool::new(false), ready: Condvar::new(), signal, clock }
    }

    pub(crate) fn stages(&self) -> MutexGuard<'_, Stages<T>> {
        locked(&self.stages)
    }

    pub(crate) fn now(&self) -> Moment {
        self.clock.now()
    }

    pub(crate) fn paused(&self) -> bool {
        self.signal.paused()
    }

    pub(crate) fn hold<'a>(&self, stages: MutexGuard<'a, Stages<T>>, patience: Duration) -> MutexGuard<'a, Stages<T>> {
        waited(&self.ready, stages, patience)
    }

    pub(crate) fn notify(&self, mut stages: MutexGuard<'_, Stages<T>>) {
        stages.settle(self.clock.now());
        if stages.idle() || self.roused.load(Ordering::SeqCst) {
            self.dry.notify_all();
        }
        drop(stages);
        self.ready.notify_all();
        self.signal.stir();
    }

    pub(crate) fn draw(&self, mut stages: MutexGuard<'_, Stages<T>>, place: usize, fits: Fits<'_, T>) -> Drawn<T> {
        let crowded = stages.full(place);
        let units = stages.take(place, fits);
        let started = self.now();
        stages.settle(started);
        let eased = crowded && !stages.full(place);
        drop(stages);
        if eased {
            self.ready.notify_all();
            self.signal.stir();
        }
        Drawn { units, crowded, started }
    }

    pub(crate) fn wait_dry(&self, most: Duration) -> bool {
        let pending = |stages: &mut Stages<T>| !stages.idle() && !self.roused.load(Ordering::SeqCst);
        let stages = awaited(&self.dry, self.stages(), most, pending);
        self.roused.store(false, Ordering::SeqCst);
        stages.idle()
    }

    pub(crate) fn rouse(&self) {
        self.roused.store(true, Ordering::SeqCst);
    }

    pub(crate) fn tallies(&self) -> Vec<Tally> {
        let mut stages = self.stages();
        stages.settle(self.clock.now());
        stages.tallies()
    }
}
