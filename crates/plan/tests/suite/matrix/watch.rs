use std::collections::BTreeMap;
use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::hosting::{DeviceId, DevicePlace, Hosting, ModelId};

use crate::world::{busy_on, free, holding, truth};

use super::loads::Guessed;
use super::run::{Stage, budget, fitting};
use super::stays::kept_out;

const UNSETTLED: Duration = Duration::from_millis(2_500);
const SHORT: Duration = Duration::from_secs(24);
const IDLE: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(crate) struct Watch {
    pub(crate) faults: Vec<String>,
    held_short: BTreeMap<DeviceId, Moment>,
    short: BTreeMap<DeviceId, Moment>,
    idle: BTreeMap<DeviceId, Moment>,
}

fn moving(stage: &Stage, device: DeviceId) -> bool {
    let world = &stage.world;
    busy_on(world, device).is_some()
        || world.loading.keys().any(|hosting| hosting.device == device)
        || world.leaving.keys().any(|hosting| hosting.device == device)
}

fn lasting(marks: &mut BTreeMap<DeviceId, Moment>, device: DeviceId, holding: Option<Moment>) -> Duration {
    let Some(now) = holding else {
        marks.remove(&device);
        return Duration::ZERO;
    };
    now.since(*marks.entry(device).or_insert(now))
}

fn needed(stage: &Stage, hosting: Hosting) -> bool {
    stage.world.waiting(hosting.model) > 0
}

fn speed_of(stage: &Stage, model: ModelId) -> f64 {
    let lodged = stage.world.ready.iter().chain(stage.world.loading.iter().map(|(hosting, load)| (hosting, &load.1)));
    let of = lodged.filter(|(hosting, _)| hosting.model == model);
    of.filter_map(|(hosting, size)| Some(truth(&stage.world, *hosting, *size)?.a_second)).sum()
}

fn would_help(stage: &Stage, device: DeviceId, model: ModelId) -> bool {
    let units = Duration::from_secs(stage.world.waiting(model)).as_secs_f64();
    let lodged = stage.world.held.keys().any(|hosting| *hosting == Hosting { model, device });
    let here = fitting(stage, model).filter(|(at, _)| *at == device);
    let Some((_, best)) = here.max_by(|one, other| one.1.a_second.total_cmp(&other.1.a_second)) else { return false };
    let elsewhere = speed_of(stage, model);
    if units <= 0.0 || lodged {
        return false;
    }
    let with = best.load.as_secs_f64() + units / (elsewhere + best.a_second);
    elsewhere <= 0.0 || units / elsewhere > 2.0_f64.mul_add(with, 5.0)
}

fn wasted(stage: &Stage, device: DeviceId) -> Option<ModelId> {
    let busy = stage.world.held.keys().any(|hosting| hosting.device == device && needed(stage, *hosting));
    if moving(stage, device) || busy || budget(stage, device) == 0 {
        return None;
    }
    let card = |at: DeviceId| matches!(at.place, DevicePlace::Card(_));
    let left_to_cards = |model: ModelId| !card(device) && fitting(stage, model).any(|(at, _)| card(at));
    let mut offered = stage.cell.models.offered.iter().copied().filter(|model| !left_to_cards(*model));
    offered.find(|model| would_help(stage, device, *model) && !kept_out(stage, device, *model))
}

impl Watch {
    pub(crate) fn look(&mut self, stage: &Stage) {
        let now = stage.world.now;
        for (device, total) in &stage.totals {
            let read = !stage.world.unread.contains(device);
            let short = read && holding(&stage.world, *device) > 0 && free(&stage.world, *device) < total / 10;
            let still = short && !moving(stage, *device);
            if lasting(&mut self.held_short, *device, still.then_some(now)) > UNSETTLED {
                self.note(format!("{now:?}: budget: {device:?} holds models under a tenth and nothing moves"));
            }
            if lasting(&mut self.short, *device, short.then_some(now)) > SHORT {
                self.note(format!("{now:?}: budget: {device:?} stays under a tenth while models are held"));
            }
            let waste = wasted(stage, *device).filter(|_| stage.cell.guessed == Guessed::Exact);
            if lasting(&mut self.idle, *device, waste.map(|_| now)) > IDLE {
                let held: Vec<_> = stage
                    .world
                    .held
                    .keys()
                    .filter(|hosting| hosting.device == *device)
                    .map(|hosting| hosting.model.0)
                    .collect();
                self.note(format!(
                    "{now:?}: idle: {device:?} holding {held:?} idles while {waste:?} waits and would end sooner there"
                ));
            }
        }
    }

    fn note(&mut self, fault: String) {
        let kind = fault.split_once(": ").map_or(fault.as_str(), |(_, rest)| rest);
        if !self.faults.iter().any(|known| known.ends_with(kind)) {
            self.faults.push(fault);
        }
    }
}
