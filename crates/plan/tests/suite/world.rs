mod queue;
mod steps;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::hosting::ModelGroup;
use sift_plan::hosting::{DeviceId, Hosting, ModelId};
use sift_plan::lodgings::Supply;
use sift_plan::planner::{Happening, Planner, Reason};
use sift_plan::prices::{Price, Prices};
use sift_testkit::seeded::Seeded;

use crate::{RANKING, TEXT};
use queue::{Call, Queue};
pub(crate) use steps::{free, holding, truth};

const TICK: Duration = Duration::from_millis(100);
const AT_ONCE: Duration = Duration::from_millis(1);
const CALL_UNITS: u64 = 4_096;
const SEARCH_UNITS: u64 = 256;
pub(crate) const UNREAD: u64 = u64::MAX >> 1;

#[derive(Clone, Copy)]
pub(crate) struct Truth {
    pub(crate) size: u32,
    pub(crate) bytes: u64,
    pub(crate) a_second: f64,
    pub(crate) load: Duration,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Interest {
    Searched,
    Unsearched,
}

#[derive(Clone, Copy)]
pub(crate) struct Guess {
    pub(crate) searched: bool,
    pub(crate) off: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Event {
    Load(Hosting, u32),
    Refused(Hosting, u32),
    Unload(Hosting, Reason),
    Began(Hosting, bool),
    Changed,
    Asked,
}

pub(crate) struct Pace {
    pub(crate) tick: Duration,
    pub(crate) jitter: u64,
    pub(crate) call: u64,
    pub(crate) rows: BTreeMap<ModelId, u64>,
    pub(crate) search: u64,
}

impl Default for Pace {
    fn default() -> Self {
        Self { tick: TICK, jitter: 0, call: CALL_UNITS, rows: BTreeMap::new(), search: SEARCH_UNITS }
    }
}

#[derive(Default)]
pub(crate) struct Told {
    pub(crate) loads: Vec<Hosting>,
    pub(crate) unloads: Vec<(Hosting, Reason)>,
    pub(crate) failed: Vec<(Moment, Hosting)>,
    pub(crate) calls: Vec<(Hosting, bool)>,
    pub(crate) faults: Vec<String>,
    pub(crate) delayed: Vec<String>,
    pub(crate) done: BTreeMap<ModelId, u64>,
    pub(crate) searched: Vec<Duration>,
    pub(crate) events: Vec<(Moment, Event)>,
}

pub(crate) struct World {
    pub(crate) now: Moment,
    pub(crate) told: Told,
    pub(crate) pace: Pace,
    seeded: Seeded,
    planner: Planner,
    pub(crate) totals: BTreeMap<DeviceId, u64>,
    pub(crate) others: BTreeMap<DeviceId, u64>,
    pub(crate) unread: BTreeSet<DeviceId>,
    truths: BTreeMap<Hosting, Vec<Truth>>,
    prices: BTreeMap<Hosting, Prices>,
    pub(crate) held: BTreeMap<Hosting, u64>,
    pub(crate) loading: BTreeMap<Hosting, (Moment, u32)>,
    turns: BTreeMap<Hosting, Moment>,
    pub(crate) hangs: BTreeSet<Hosting>,
    pub(crate) ready: BTreeMap<Hosting, u32>,
    pub(crate) leaving: BTreeMap<Hosting, Moment>,
    stirred: bool,
    running: BTreeMap<DeviceId, Call>,
    queues: BTreeMap<ModelId, Queue>,
    pub(crate) asked: BTreeMap<ModelId, Vec<Moment>>,
}

impl World {
    pub(crate) fn new(seed: u64) -> Self {
        Self {
            now: Moment::at(0),
            told: Told::default(),
            pace: Pace::default(),
            seeded: Seeded::new(seed),
            planner: Planner::default(),
            totals: BTreeMap::new(),
            others: BTreeMap::new(),
            unread: BTreeSet::new(),
            truths: BTreeMap::new(),
            prices: BTreeMap::new(),
            held: BTreeMap::new(),
            loading: BTreeMap::new(),
            turns: BTreeMap::new(),
            hangs: BTreeSet::new(),
            ready: BTreeMap::new(),
            leaving: BTreeMap::new(),
            stirred: false,
            running: BTreeMap::new(),
            queues: BTreeMap::new(),
            asked: BTreeMap::new(),
        }
    }

    pub(crate) fn device(mut self, device: DeviceId, total: u64) -> Self {
        came(&mut self, device, total);
        self
    }

    pub(crate) fn hosting(mut self, hosting: Hosting, truth: Truth, interest: Interest) -> Self {
        let off = 0.5 + Duration::from_millis(self.seeded.below(1_500)).as_secs_f64();
        self.priced(hosting, truth, Guess { searched: interest == Interest::Searched, off })
    }

    pub(crate) fn priced(mut self, hosting: Hosting, truth: Truth, guess: Guess) -> Self {
        let Guess { searched, off } = guess;
        let price = Price { size: truth.size, bytes: truth.bytes, each: off / truth.a_second, built: true };
        let prices = Prices {
            group: group_of(hosting.model),
            searched,
            sizes: vec![price],
            load: truth.load.mul_f64(off),
            build: Duration::ZERO,
        };
        offer(&mut self, hosting, vec![truth], prices);
        self
    }

    pub(crate) fn others(&mut self, device: DeviceId, bytes: u64) {
        self.others.insert(device, bytes);
        self.told.events.push((self.now, Event::Changed));
    }

    pub(crate) fn work(&mut self, model: ModelId, units: u64, worth: f64) {
        self.queues.entry(model).or_default().add(units, worth, self.now);
    }

    pub(crate) fn search(&mut self, model: ModelId, stay: Duration) {
        let queue = self.queues.entry(model).or_default();
        queue.searches = queue.searches.saturating_add(1);
        self.asked.entry(model).or_default().push(self.now);
        self.told.events.push((self.now, Event::Asked));
        self.planner.hear(self.now, Happening::Sought { model, stay });
    }

    pub(crate) fn waiting(&self, model: ModelId) -> u64 {
        self.queues.get(&model).map_or(0, Queue::units)
    }

    pub(crate) fn tick(&mut self) {
        steps::finish(self);
        steps::report(self);
        self.planner.lapse(self.now);
        for told in self.planner.direct(self.now) {
            steps::obey(self, told);
        }
        steps::begin(self);
        self.now = next(self);
        self.stirred = false;
    }

    pub(crate) fn run(&mut self, span: Duration) {
        let until = self.now.after(span);
        while self.now < until {
            self.tick();
        }
    }
}

pub(crate) fn group_of(model: ModelId) -> ModelGroup {
    if model == RANKING { ModelGroup(TEXT.0) } else { ModelGroup(model.0) }
}

fn next(world: &World) -> Moment {
    let calls = world.running.values().map(|call| call.told);
    let ends = calls.chain(world.loading.values().map(|load| load.0)).chain(world.leaving.values().copied());
    let limit = world.now.after(if world.stirred { AT_ONCE } else { world.pace.tick });
    ends.filter(|at| *at > world.now).min().map_or(limit, |at| at.min(limit))
}

pub(crate) fn delay(world: &mut World) -> Duration {
    Duration::from_millis(world.seeded.below(world.pace.jitter))
}

pub(crate) fn offer(world: &mut World, hosting: Hosting, truths: Vec<Truth>, prices: Prices) {
    world.truths.insert(hosting, truths);
    world.prices.insert(hosting, prices.clone());
    world.planner.supply(world.now, Supply::Priced { hosting, prices });
}

pub(crate) fn came(world: &mut World, device: DeviceId, total: u64) {
    world.totals.insert(device, total);
    let told = if world.unread.contains(&device) { UNREAD } else { total };
    world.planner.supply(world.now, Supply::Came { device, total: told });
    world.told.events.push((world.now, Event::Changed));
}

pub(super) fn cut_off(world: &mut World, device: DeviceId) {
    let Some(call) = world.running.remove(&device) else { return };
    let queue = world.queues.entry(call.hosting.model).or_default();
    if call.search {
        queue.searches = queue.searches.saturating_add(1);
    } else {
        queue.add(call.units, 1.0, world.now);
    }
}

pub(crate) fn went(world: &mut World, device: DeviceId) {
    cut_off(world, device);
    let gone: Vec<Hosting> = world.truths.keys().filter(|hosting| hosting.device == device).copied().collect();
    for hosting in gone {
        if world.held.remove(&hosting).is_some() {
            world.planner.hear(world.now, Happening::Unloaded { hosting });
        }
        world.loading.remove(&hosting);
        world.turns.remove(&hosting);
        world.ready.remove(&hosting);
        world.leaving.remove(&hosting);
        world.truths.remove(&hosting);
        world.prices.remove(&hosting);
    }
    world.totals.remove(&device);
    world.others.remove(&device);
    world.planner.supply(world.now, Supply::Went { device });
    world.told.events.push((world.now, Event::Changed));
}

pub(crate) fn busy_on(world: &World, device: DeviceId) -> Option<Hosting> {
    world.running.get(&device).map(|call| call.hosting)
}
