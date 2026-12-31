use sift_engine::config::Config;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_model::libraries::ModelRoute;
use sift_model::offered::Provided;
use sift_serve::wire::setup::SetupState;

use crate::models::{RemoteRun, run_elsewhere, station};
use crate::setup::proving::{Startable, run_there};

pub(crate) fn moved(home: &Home, was: &Config, remote: Option<&RemoteRun>) -> Result<SetupState, Fault> {
    let stays = run_elsewhere(was).as_ref() == remote || !station(home, was, remote)?;
    Ok(if stays { SetupState::Kept } else { SetupState::Set })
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
