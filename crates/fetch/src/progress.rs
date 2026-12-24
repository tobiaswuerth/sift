use std::sync::Mutex;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Moment};

pub const TOLD_EVERY: Duration = Duration::from_secs(1);
const NANOS_PER_SECOND: u128 = 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Headway {
    Arriving,
    Whole,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arrived<'a> {
    pub load: &'a str,
    pub held: u64,
    pub length: u64,
    pub rate: u64,
    pub headway: Headway,
}

pub trait Onlooker: Send {
    fn tell(&mut self, step: &Arrived<'_>);
}

pub struct Silent;

impl Onlooker for Silent {
    fn tell(&mut self, _step: &Arrived<'_>) {}
}

pub(crate) trait Hearer: Sync {
    fn hear(&self, step: &Arrived<'_>);
}

impl Hearer for Mutex<&mut dyn Onlooker> {
    fn hear(&self, step: &Arrived<'_>) {
        locked(self).tell(step);
    }
}

struct Rate {
    began: Moment,
    told: Moment,
    arrived: u64,
}

impl Rate {
    fn begin(clock: &dyn Clock) -> Self {
        let now = clock.now();
        Self { began: now, told: now, arrived: 0 }
    }

    fn rate(&mut self, clock: &dyn Clock, arrived: u64) -> Option<u64> {
        self.arrived = self.arrived.saturating_add(arrived);
        let now = clock.now();
        if now.since(self.told) < TOLD_EVERY {
            return None;
        }
        self.told = now;
        Some(self.rated(now))
    }

    fn rated(&self, now: Moment) -> u64 {
        let arrived = u128::from(self.arrived).saturating_mul(NANOS_PER_SECOND);
        let rate = arrived.checked_div(now.since(self.began).as_nanos()).unwrap_or_default();
        u64::try_from(rate).unwrap_or(u64::MAX)
    }
}

struct CountedBytes {
    held: u64,
    pace: Option<Rate>,
}

pub struct LoadTally<'a> {
    load: &'a str,
    length: u64,
    clock: &'a dyn Clock,
    counted: Mutex<CountedBytes>,
    hearer: &'a dyn Hearer,
}

impl<'a> LoadTally<'a> {
    pub(crate) fn begin(load: &'a str, length: u64, clock: &'a dyn Clock, hearer: &'a dyn Hearer) -> Self {
        let counted = Mutex::new(CountedBytes { held: 0, pace: None });
        Self { load, length, clock, counted, hearer }
    }

    pub(crate) fn start(&self) {
        locked(&self.counted).pace.get_or_insert_with(|| Rate::begin(self.clock));
    }

    pub(crate) fn tell(&self, headway: Headway) {
        let counted = locked(&self.counted);
        let rate = counted.pace.as_ref().map_or(0, |pace| pace.rated(self.clock.now()));
        self.pass(counted.held, rate, headway);
    }

    fn pass(&self, held: u64, rate: u64, headway: Headway) {
        self.hearer.hear(&Arrived { load: self.load, held, length: self.length, rate, headway });
    }

    pub(crate) fn hold(&self, bytes: u64) {
        let mut counted = locked(&self.counted);
        counted.held = counted.held.saturating_add(bytes);
    }

    pub(crate) fn arrive(&self, bytes: u64) {
        let mut counted = locked(&self.counted);
        counted.held = counted.held.saturating_add(bytes);
        let pace = counted.pace.get_or_insert_with(|| Rate::begin(self.clock));
        if let Some(rate) = pace.rate(self.clock, bytes) {
            self.pass(counted.held, rate, Headway::Arriving);
        }
    }
}
