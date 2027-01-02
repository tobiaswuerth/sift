mod bounds;
mod beside;
mod chain;
mod copies;
mod errors;
mod feeding;
mod hanging;
mod keeping;
mod limits;
mod lasting;
mod marks;
mod pausing;
mod preparing;
mod heavy;
mod matrix;
mod plans;
mod properties;
mod refusals;
mod renewal;
mod resizing;
mod returning;
mod review;
mod stays;
mod together;
mod rules;
mod settling;
mod turns;
mod unanswered;
mod weighing;
mod world;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::backlog::Backlog;
use sift_plan::hosting::{DeviceId, DevicePlace, Hosting, ModelId};
use sift_plan::situation::{Footing, Situation};

pub(crate) const GB: u64 = 1_000_000_000;
pub(crate) const TEXT: ModelId = ModelId(0);
pub(crate) const PAGE: ModelId = ModelId(1);
pub(crate) const READING: ModelId = ModelId(2);
pub(crate) const DESCRIBING: ModelId = ModelId(3);
pub(crate) const RANKING: ModelId = ModelId(4);

pub(crate) const fn card(number: u32) -> DeviceId {
    DeviceId { machine: 0, place: DevicePlace::Card(number) }
}

pub(crate) const fn on(model: ModelId, device: DeviceId) -> Hosting {
    Hosting { model, device }
}

pub(crate) const fn tenths(gigabytes: u64) -> u64 {
    gigabytes.saturating_mul(GB) / 10
}

pub(crate) struct Sketch {
    pub(crate) situation: Situation,
}

impl Sketch {
    pub(crate) const fn new() -> Self {
        let situation = Situation {
            now: Moment::at(0),
            budgets: BTreeMap::new(),
            footings: BTreeMap::new(),
            loaded: BTreeMap::new(),
            engaged: BTreeSet::new(),
            backlogs: BTreeMap::new(),
            wanted: BTreeSet::new(),
            pressing: BTreeSet::new(),
            untried: BTreeSet::new(),
            unused: BTreeSet::new(),
            outrun: BTreeSet::new(),
            fitting: BTreeSet::new(),
            calls: BTreeMap::new(),
        };
        Self { situation }
    }

    pub(crate) fn device(mut self, device: DeviceId, budget: u64) -> Self {
        self.situation.budgets.insert(device, budget);
        self
    }

    pub(crate) fn footing(mut self, hosting: Hosting, size: u32, shape: [f64; 3]) -> Self {
        let [gigabytes, a_second, load] = shape;
        let load = Duration::from_secs_f64(load);
        let bytes = Duration::from_secs_f64(gigabytes).as_nanos().try_into().unwrap_or(u64::MAX);
        let footing = Footing { size, bytes, each: a_second.recip(), ready: load, load };
        self.situation.footings.entry(hosting).or_default().push(footing);
        self
    }

    pub(crate) fn backlog(mut self, model: ModelId, units: u64, worth: f64) -> Self {
        let head = worth / Duration::from_secs(units).as_secs_f64();
        self.situation.backlogs.insert(model, Backlog { units, searches: 0, worth, head, since: Moment::at(0) });
        self
    }

    pub(crate) fn sought(mut self, model: ModelId) -> Self {
        self.situation.wanted.insert(model);
        self.situation.pressing.insert(model);
        self
    }
}
