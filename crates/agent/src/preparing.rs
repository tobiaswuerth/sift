use std::time::Duration;

use sift_core::time::spanned;
use sift_plan::hosting::{Hosting, ModelId};
use sift_plan::planner::{prepares, preparing_usual};

use crate::machine::{Machine, PER_CENT, Stands};

pub(crate) fn preparing(machine: &Machine, at: Hosting) -> Option<String> {
    if !prepares(&machine.planner, at) {
        return None;
    }
    let takes = preparing_usual(&machine.planner, at).map_or_else(String::new, |usual| {
        let seconds = Duration::from_secs(usual.as_secs().max(1));
        format!("takes about {} and ", spanned(seconds))
    });
    let step = machine.key(at).and_then(|worker| machine.workers.get(&worker)?.steps.get(&at.model.0));
    let share = step.and_then(|step| u64::from(step.step).saturating_mul(PER_CENT).checked_div(u64::from(step.steps)));
    let so_far = share.map_or_else(String::new, |share| format!(": {share} % is done"));
    Some(format!("it is being prepared for this device, which {takes}is done once{so_far}"))
}

pub(crate) fn awaited_preparing(machine: &Machine, model: ModelId) -> Option<String> {
    let lodged = machine.workers.iter().filter_map(|(key, seat)| Some((key.device, seat.hosted.get(&model)?)));
    let coming = lodged.filter(|(_, hosted)| hosted.stands != Stands::Leaving);
    let said: Option<Vec<String>> = coming.map(|(device, _)| preparing(machine, Hosting { model, device })).collect();
    said?.into_iter().next()
}
