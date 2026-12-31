use std::collections::{BTreeMap, BTreeSet};

use sift_core::num::real;

use crate::backlog::Owed;
use crate::hosting::ModelId;
use crate::situation::Situation;

pub(crate) const DONE: f64 = 1e-9;

pub(crate) struct Undone<'a> {
    situation: &'a Situation,
    left: BTreeMap<ModelId, f64>,
    asked: BTreeMap<ModelId, f64>,
    answered: BTreeMap<ModelId, f64>,
}

fn units_of(units: &BTreeMap<ModelId, f64>, model: ModelId) -> f64 {
    units.get(&model).copied().unwrap_or(0.0)
}

impl<'a> Undone<'a> {
    pub(crate) fn begin(situation: &'a Situation) -> Self {
        let left = situation.backlogs.iter().map(|(model, backlog)| (*model, real(backlog.units))).collect();
        let searched = situation.backlogs.iter().filter(|(_, backlog)| backlog.searches > 0);
        let asked = searched.map(|(model, backlog)| (*model, real(backlog.searches.min(backlog.units)))).collect();
        Self { situation, left, asked, answered: BTreeMap::new() }
    }

    pub(crate) fn waits(&self, model: ModelId) -> bool {
        units_of(&self.left, model) > DONE
    }

    pub(crate) fn outlasts(&self, model: ModelId, taken: u64) -> bool {
        units_of(&self.left, model) > real(taken)
    }

    pub(crate) fn calling(&self, model: ModelId) -> bool {
        units_of(&self.asked, model) > DONE
    }

    pub(crate) fn pressing(&self, model: ModelId) -> bool {
        self.calling(model) || (self.situation.pressing.contains(&model) && !self.asked.contains_key(&model))
    }

    pub(crate) fn first_units(&self, model: ModelId) -> f64 {
        units_of(&self.asked, model).max(1.0)
    }

    pub(crate) fn owed(&self, model: ModelId, later: f64) -> Option<Owed> {
        let backlog = self.situation.backlogs.get(&model)?;
        let owed = backlog.owed(units_of(&self.left, model), self.situation.now);
        Some(Owed { waited: owed.waited + later, ..owed })
    }

    pub(crate) fn soonest(&self, rates: &BTreeMap<ModelId, f64>) -> Option<f64> {
        let ends = rates.iter().flat_map(|(model, rate)| {
            let units = [units_of(&self.left, *model), units_of(&self.asked, *model)];
            units.into_iter().filter(|units| *units > DONE).map(move |units| units / rate)
        });
        ends.min_by(f64::total_cmp)
    }

    pub(crate) fn work(&mut self, rates: &BTreeMap<ModelId, f64>, step: f64, ends: f64) {
        for (model, rate) in rates {
            let done = |units: f64| Some(rate.mul_add(-step, units)).filter(|left| *left > DONE).unwrap_or(0.0);
            self.left.entry(*model).and_modify(|units| *units = done(*units));
            let called = self.calling(*model);
            self.asked.entry(*model).and_modify(|units| *units = done(*units));
            if called && !self.calling(*model) {
                self.answered.insert(*model, ends);
            }
        }
    }

    pub(crate) fn answer(&self, model: ModelId) -> Option<f64> {
        self.answered.get(&model).copied()
    }
}

pub(crate) fn call_of(situation: &Situation, model: ModelId, rows: u32) -> u64 {
    let ran = situation.calls.get(&model).copied().unwrap_or(0);
    let searched = situation.backlogs.get(&model).map_or(0, |backlog| backlog.searches);
    ran.max(searched).max(u64::from(rows))
}

pub(crate) fn unserved(undone: &Undone<'_>) -> BTreeSet<ModelId> {
    undone.left.keys().copied().filter(|model| undone.waits(*model)).collect()
}

pub(crate) fn stranded(undone: &Undone<'_>) -> f64 {
    let cheapest = |model: ModelId| {
        let known = undone.situation.footings.iter().filter(|(hosting, _)| hosting.model == model);
        known.flat_map(|(_, footings)| footings).map(|footing| footing.each).min_by(f64::total_cmp)
    };
    let waits = undone.left.iter().filter(|(model, _)| undone.waits(**model));
    waits.map(|(model, left)| left * cheapest(*model).unwrap_or(1.0)).sum()
}
