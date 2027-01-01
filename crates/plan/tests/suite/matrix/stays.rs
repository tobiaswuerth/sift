use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::hosting::{DeviceId, Hosting, ModelId};

use crate::world::World;

use super::run::{Stage, budget, fitting};

struct SearchStay {
    span: Duration,
    until: Moment,
}

#[derive(Default)]
pub(crate) struct SearchStays {
    of: BTreeMap<ModelId, SearchStay>,
}

impl SearchStays {
    pub(crate) fn begin(&mut self, model: ModelId, now: Moment, span: Duration) {
        self.of.insert(model, SearchStay { span, until: now.after(span) });
    }

    pub(crate) fn look(&mut self, world: &World) {
        for (model, stay) in &mut self.of {
            if world.asked.get(model).is_some_and(|asked| !asked.is_empty()) {
                stay.until = world.now.after(stay.span);
            }
        }
    }

    fn keeps(&self, model: ModelId, now: Moment) -> bool {
        self.of.get(&model).is_some_and(|stay| stay.until > now)
    }
}

fn kept(stage: &Stage, hosting: Hosting) -> bool {
    let copies = stage.world.held.keys().filter(|other| other.model == hosting.model);
    let roomiest = copies.max_by_key(|copy| (budget(stage, copy.device), Reverse(**copy)));
    roomiest == Some(&hosting) && stage.stays.keeps(hosting.model, stage.world.now)
}

pub(crate) fn kept_out(stage: &Stage, device: DeviceId, model: ModelId) -> bool {
    let there = stage.world.held.iter().filter(|(hosting, _)| hosting.device == device && kept(stage, **hosting));
    let kept: u64 = there.map(|(_, bytes)| *bytes).sum();
    let mut forms = fitting(stage, model).filter(|(at, _)| *at == device);
    kept > 0 && forms.all(|(_, truth)| truth.bytes.saturating_add(kept) > budget(stage, device))
}

pub(crate) fn waits_for_a_stay(stage: &Stage) -> bool {
    let kept_out_everywhere = |model: &ModelId| {
        let mut places = fitting(stage, *model).map(|(device, _)| device).peekable();
        places.peek().is_some() && places.all(|device| kept_out(stage, device, *model))
    };
    let mut waiting = stage.cell.models.offered.iter().filter(|model| stage.world.waiting(**model) > 0);
    waiting.any(kept_out_everywhere)
}
