use std::collections::BTreeMap;
use std::sync::Mutex;

use sift_core::held::locked;

use crate::link::MOST_USED;
use crate::role::WorkOwed;

pub const MOST_OWING: usize = 64;

#[derive(Default)]
struct PassesOwing {
    passes: BTreeMap<u64, WorkOwed>,
}

impl PassesOwing {
    fn take(&mut self, owed: WorkOwed) {
        if owed.units == 0 {
            self.passes.remove(&owed.by);
        } else if self.passes.len() < MOST_OWING || self.passes.contains_key(&owed.by) {
            self.passes.insert(owed.by, owed);
        }
    }

    fn summed(&self) -> WorkOwed {
        let owing = || self.passes.values();
        let units = owing().map(|owed| owed.units).fold(0, u64::saturating_add);
        let worth: f64 = owing().map(|owed| owed.worth).sum();
        let head = owing().map(|owed| owed.head).fold(0.0, f64::max);
        let waited = owing().map(|owed| owed.waited).max().unwrap_or_default();
        WorkOwed { units, worth, head, waited, by: 0 }
    }
}

#[derive(Default)]
pub(crate) struct OwedWork {
    models: Mutex<[PassesOwing; MOST_USED]>,
    pub(crate) telling: Mutex<()>,
}

impl OwedWork {
    pub(crate) fn backlog(&self, model: u32) -> u64 {
        let at = usize::try_from(model.saturating_sub(1)).unwrap_or(usize::MAX);
        locked(&self.models).get(at).map_or(0, |owing| owing.summed().units)
    }

    pub(crate) fn take(&self, model: u32, owed: WorkOwed) -> Option<WorkOwed> {
        let at = usize::try_from(model.saturating_sub(1)).unwrap_or(usize::MAX);
        let mut models = locked(&self.models);
        let owing = models.get_mut(at)?;
        owing.take(owed);
        Some(owing.summed())
    }
}
