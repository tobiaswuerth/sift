use sift_fetch::libraries::labelled;
use sift_model::libraries::ModelRoute;
use sift_serve::wire::setup::{SetupState, SetupStep};

fn unbrought(what: &str, state: SetupState, why: Option<&str>) -> Option<String> {
    let why = why?;
    Some(if state == SetupState::Failed { format!("{what} could not be brought: {why}") } else { why.to_owned() })
}

fn unusable(package: Option<&str>, why: Option<&str>) -> Option<String> {
    Some(format!("{} cannot be used: {}", package?, why?))
}

fn started(package: &str, device: Option<&str>, why: Option<&str>) -> String {
    let on = |route: &str| if route == ModelRoute::Cpu.word() { "runs on the processor" } else { "runs on the GPU" };
    let runs = device.map_or("does not run", on);
    let note = why.map_or_default(|why| format!(": {why}"));
    format!("{package} {runs}{note}")
}

pub(crate) fn spoken(step: &SetupStep<'_>) -> Option<String> {
    match *step {
        SetupStep::Libraries { route, state, why, .. } => unbrought(&labelled(route), state, why),
        SetupStep::Download { package, state, why, .. } => unbrought(package, state, why),
        SetupStep::Model { package, why, .. } | SetupStep::Ranker { package, why, .. } => unusable(package, why),
        SetupStep::Start { package, state: SetupState::Wanted, .. } => Some(format!("{package} would be started once")),
        SetupStep::Start { package, device, why, .. } => Some(started(package, device, why)),
        SetupStep::Home { .. } | SetupStep::Route { .. } | SetupStep::Ready { .. } => None,
    }
}
