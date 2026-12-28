use std::path::Path;
use std::time::Duration;

use sift_agent::door::{AgentDoor, found, withdraw};
use sift_core::time::Deadline;
use sift_engine::home::Home;
use sift_store::failure::Failure;
use sift_store::lock::Lock;

pub(crate) const DOOR_READ: Duration = Duration::from_secs(5);
pub(crate) const DOOR_LOOK: Duration = Duration::from_millis(50);

pub(crate) fn announced(home: &Home, folder: &Path) -> Result<Option<AgentDoor>, Failure> {
    found(home.files.as_ref(), folder, Deadline::within(home.clock.as_ref(), DOOR_READ))
}

pub(crate) fn tended(home: &Home, folder: &Path) -> Result<Option<AgentDoor>, Failure> {
    let Some(door) = announced(home, folder)? else { return Ok(None) };
    match Lock::hold(folder) {
        Ok(_unheld) => withdraw(home.files.as_ref(), folder).map(|()| None),
        Err(Failure::Owned(_)) => Ok(Some(door)),
        Err(failure) => Err(failure),
    }
}
