use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use sift_core::time::Moment;

use crate::backlog::Backlog;
use crate::hosting::{DeviceId, Hosting, ModelId};

pub const MOST_FOOTINGS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footing {
    pub size: u32,
    pub bytes: u64,
    pub each: f64,
    pub ready: Duration,
    pub load: Duration,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Situation {
    pub now: Moment,
    pub budgets: BTreeMap<DeviceId, u64>,
    pub footings: BTreeMap<Hosting, Vec<Footing>>,
    pub loaded: BTreeMap<Hosting, u32>,
    pub engaged: BTreeSet<Hosting>,
    pub backlogs: BTreeMap<ModelId, Backlog>,
    pub wanted: BTreeSet<ModelId>,
    pub pressing: BTreeSet<ModelId>,
    pub untried: BTreeSet<Hosting>,
    pub unused: BTreeSet<Hosting>,
    pub outrun: BTreeSet<Hosting>,
    pub fitting: BTreeSet<Hosting>,
    pub calls: BTreeMap<ModelId, u64>,
}

impl Situation {
    #[must_use]
    pub fn footing(&self, hosting: Hosting, size: u32) -> Option<Footing> {
        self.footings.get(&hosting)?.iter().take(MOST_FOOTINGS).find(|footing| footing.size == size).copied()
    }

    pub(crate) fn has_use_of(&self, model: ModelId) -> bool {
        self.wanted.contains(&model) || self.backlogs.get(&model).is_some_and(|backlog| backlog.units > 0)
    }

    #[must_use]
    pub fn takes(&self, hosting: Hosting) -> bool {
        let budget = self.budget(hosting.device);
        let mut footings = self.footings.get(&hosting).into_iter().flatten().take(MOST_FOOTINGS);
        footings.any(|footing| footing.bytes <= budget || self.loaded.contains_key(&hosting))
    }

    pub(crate) fn may_take(&self, hosting: Hosting) -> bool {
        self.takes(hosting) || (self.fitting.contains(&hosting) && self.budget(hosting.device) > 0)
    }

    #[must_use]
    pub fn budget(&self, device: DeviceId) -> u64 {
        self.budgets.get(&device).copied().unwrap_or(0)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Standings {
    sizes: BTreeMap<Hosting, u32>,
}

impl Standings {
    #[must_use]
    pub fn of(loaded: &BTreeMap<Hosting, u32>) -> Self {
        Self { sizes: loaded.clone() }
    }

    #[must_use]
    pub fn sized(&self, hosting: Hosting) -> Option<u32> {
        self.sizes.get(&hosting).copied()
    }

    #[must_use]
    pub fn stands(&self, hosting: Hosting) -> bool {
        self.sizes.contains_key(&hosting)
    }

    #[must_use]
    pub fn with(&self, hosting: Hosting, size: u32) -> Self {
        let mut sizes = self.sizes.clone();
        sizes.insert(hosting, size);
        Self { sizes }
    }

    #[must_use]
    pub fn without(&self, hosting: Hosting) -> Self {
        let mut sizes = self.sizes.clone();
        sizes.remove(&hosting);
        Self { sizes }
    }

    pub fn hostings(&self) -> impl Iterator<Item = Hosting> + '_ {
        self.sizes.keys().copied()
    }
}
