use sift_store::failure::Failure;
use sift_store::lock::Lock;

use crate::config::Secret;
use crate::fault::Fault;
use crate::home::Home;
use crate::json::door::{DoorFile, FILE, door_parsed, door_printed};

pub const DOOR: &str = FILE;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Door {
    pub address: String,
    pub token: Secret,
}

fn heard(home: &Home) -> Result<Option<Door>, Fault> {
    let Some(bytes) = home.get(DOOR)? else { return Ok(None) };
    let file = door_parsed(&bytes)?;
    Ok(Some(Door { address: file.address, token: Secret::new(file.token) }))
}

#[must_use]
pub fn found(home: &Home) -> Option<Door> {
    heard(home).ok().flatten()
}

pub fn withheld(home: &Home) -> Result<bool, Fault> {
    match Lock::hold(&home.folder) {
        Ok(_free) => Ok(false),
        Err(Failure::Owned(_)) => Ok(true),
        Err(failure) => Err(failure.into()),
    }
}

pub fn announce(home: &Home, door: &Door) -> Result<(), Fault> {
    let file = DoorFile { address: door.address.clone(), token: door.token.as_str().to_owned() };
    home.put(DOOR, &door_printed(&file))
}

pub fn withdraw(home: &Home, door: &Door) -> Result<(), Fault> {
    if found(home).as_ref() == Some(door) { home.remove(DOOR) } else { Ok(()) }
}
