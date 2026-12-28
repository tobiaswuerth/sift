use sift_engine::config::Config;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_model::libraries::ModelRoute;
use sift_model::offered::Provided;
use sift_serve::wire::setup::SetupState;

use crate::models::{RemoteRun, run_elsewhere, station};
use crate::setup::conclusion::Conclusion;
use crate::setup::proving::{Startable, run_there};
use crate::setup::surroundings::Gait;

pub(crate) struct Move<'a> {
    pub(crate) home: &'a Home,
    pub(crate) was: &'a Config,
    pub(crate) gait: Gait,
}

impl Move<'_> {
    pub(crate) fn to(&self, remote: Option<&RemoteRun>, conclusion: &mut Conclusion) -> Result<SetupState, Fault> {
        if run_elsewhere(self.was).as_ref() == remote {
            return Ok(SetupState::Kept);
        }
        if !self.gait.checking() && !station(self.home, self.was, remote)? {
            return Ok(SetupState::Kept);
        }
        Ok(conclusion.done(self.gait, SetupState::Set))
    }
}

pub(crate) fn started_there(entries: &[Provided], package: &str, worker: &str) -> String {
    let provided = entries.iter().any(|entry| entry.name == package);
    let brought = if provided {
        "; that agent fetches the model's files itself where it lacks them".to_owned()
    } else {
        String::new()
    };
    let started = run_there(worker);
    format!(
        "runs on the agent at {worker}, which that machine starts with {started} once `sift setup` has run there{brought}"
    )
}

pub(crate) fn runs_on(startable: &[Startable], route: ModelRoute) -> String {
    let here = if route == ModelRoute::Cpu { "the processor" } else { "the GPU" };
    let mut places: Vec<String> = Vec::new();
    for one in startable {
        let place = one.worker.as_ref().map_or_else(|| here.to_owned(), |worker| format!("the agent at {worker}"));
        if !places.contains(&place) {
            places.push(place);
        }
    }
    if places.is_empty() { here.to_owned() } else { places.join(", ") }
}
