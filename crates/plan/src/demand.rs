use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use sift_core::time::Moment;

use crate::backlog::Backlog;
use crate::hosting::{Hosting, MOST_HOSTED, ModelId};
use crate::stay::FIRST_STAY;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stay {
    pub span: Duration,
    pub stands: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wanting {
    UntilLoaded { stay: Duration },
    Unserved { stay: Duration, until: Moment },
    Until(Moment),
}

impl Wanting {
    fn holds(self, now: Moment) -> bool {
        match self {
            Self::UntilLoaded { .. } => true,
            Self::Unserved { until, .. } | Self::Until(until) => until > now,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SoughtModels {
    wanted: BTreeMap<ModelId, Wanting>,
}

impl SoughtModels {
    pub fn seek(&mut self, model: ModelId, now: Moment, stay: Stay) {
        let wanted =
            if stay.stands { Wanting::Until(now.after(stay.span)) } else { Wanting::UntilLoaded { stay: stay.span } };
        if self.wanted.len() < MOST_HOSTED || self.wanted.contains_key(&model) {
            self.wanted.insert(model, wanted);
        }
    }

    pub fn stand(&mut self, model: ModelId, now: Moment) {
        if let Some(wanted) = self.wanted.get_mut(&model)
            && let Wanting::UntilLoaded { stay } = *wanted
        {
            *wanted = Wanting::Unserved { stay, until: now.after(stay.max(FIRST_STAY)) };
        }
    }

    pub fn serve(&mut self, model: ModelId, served: Option<Moment>) {
        if let Some(wanted) = self.wanted.get_mut(&model)
            && let (Wanting::Unserved { stay, .. }, Some(now)) = (*wanted, served)
        {
            *wanted = Wanting::Until(now.after(stay));
        }
    }

    pub fn unseek(&mut self, model: ModelId) {
        self.wanted.remove(&model);
    }

    pub fn lapse(&mut self, now: Moment) -> bool {
        let before = self.wanted.len();
        self.wanted.retain(|_, wanted| wanted.holds(now));
        self.wanted.len() != before
    }

    #[must_use]
    pub fn unanswered(&self, now: Moment) -> BTreeSet<ModelId> {
        let served = |wanted: &Wanting| matches!(wanted, Wanting::Until(_));
        self.wanted.iter().filter(|(_, wanted)| wanted.holds(now) && !served(wanted)).map(|(model, _)| *model).collect()
    }

    #[must_use]
    pub fn models(&self, now: Moment) -> BTreeSet<ModelId> {
        self.wanted.iter().filter(|(_, wanted)| wanted.holds(now)).map(|(model, _)| *model).collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkDemand {
    backlogs: BTreeMap<ModelId, Backlog>,
    engaged: BTreeMap<Hosting, u32>,
    calls: BTreeMap<ModelId, u64>,
}

impl WorkDemand {
    pub fn owe(&mut self, model: ModelId, backlog: Backlog) {
        if self.backlogs.len() < MOST_HOSTED || self.backlogs.contains_key(&model) {
            self.backlogs.insert(model, backlog);
        }
    }

    pub fn begin(&mut self, hosting: Hosting) {
        if self.engaged.len() < MOST_HOSTED || self.engaged.contains_key(&hosting) {
            let calls = self.engaged.entry(hosting).or_insert(0);
            *calls = calls.saturating_add(1);
        }
    }

    pub fn end(&mut self, hosting: Hosting) {
        let left = self.engaged.get(&hosting).map_or(0, |calls| calls.saturating_sub(1));
        if left == 0 {
            self.engaged.remove(&hosting);
        } else {
            self.engaged.insert(hosting, left);
        }
    }

    pub fn record(&mut self, model: ModelId, units: u64) {
        if self.calls.len() < MOST_HOSTED || self.calls.contains_key(&model) {
            self.calls.entry(model).and_modify(|most| *most = units.max(*most)).or_insert(units);
        }
    }

    #[must_use]
    pub const fn calls(&self) -> &BTreeMap<ModelId, u64> {
        &self.calls
    }

    pub fn forget(&mut self, hosting: Hosting) {
        self.engaged.remove(&hosting);
    }

    #[must_use]
    pub fn engaged(&self) -> BTreeSet<Hosting> {
        self.engaged.keys().copied().collect()
    }

    pub fn called(&self) -> impl Iterator<Item = ModelId> + '_ {
        self.backlogs.iter().filter(|(_, backlog)| backlog.searches > 0).map(|(model, _)| *model)
    }

    #[must_use]
    pub fn backlogs(&self) -> BTreeMap<ModelId, Backlog> {
        self.backlogs.clone()
    }
}
