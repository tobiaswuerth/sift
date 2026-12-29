use std::path::Path;
use std::sync::Arc;

use sift_agent::door::AgentDoor;
use sift_encode::dial::{AgentAt, dialled};
use sift_encode::{Reached, WorkerFault};
use sift_engine::home::Home;
use sift_plan::hung::silent;
use sift_reach::dial::Dialer;
use sift_store::failure::Failure;

use crate::agent::door::{DOOR_LOOK, tended};

const OWN_UNREACHED: &str = "that runs the models could not be reached";
const AGENT_UNSTARTED: &str = "sift's agent, which runs the models, did not open its door within ten seconds: run \
     `sift agent` by hand to see why";

fn reached(home: &Home, folder: &Path) -> Result<Option<Reached>, WorkerFault> {
    let door = tended(home, folder).map_err(|failure: Failure| WorkerFault::Ended(failure.to_string()))?;
    let Some(AgentDoor { address, token, .. }) = door else { return Ok(None) };
    let at = AgentAt { address, trusted: None };
    match dialled(&Dialer::timed(Arc::clone(&home.clock)), &at, &home.clock) {
        Ok(wires) => Ok(Some(Reached { wires, token })),
        Err(WorkerFault::Unreachable(_)) => Ok(None),
        Err(fault) => Err(WorkerFault::Ended(format!("the agent {} {OWN_UNREACHED}: {fault}", at.address))),
    }
}

pub fn reached_or_started(
    home: &Home,
    folder: &Path,
    start: &dyn Fn() -> Result<(), WorkerFault>,
) -> Result<Reached, WorkerFault> {
    if let Some(running) = reached(home, folder)? {
        return Ok(running);
    }
    start()?;
    let began = home.clock.now();
    loop {
        if let Some(started) = reached(home, folder)? {
            return Ok(started);
        }
        if silent(began, home.clock.now()) {
            return Err(WorkerFault::Unreachable(AGENT_UNSTARTED.to_owned()));
        }
        home.clock.rest(DOOR_LOOK);
    }
}
