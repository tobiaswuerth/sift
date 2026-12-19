use crate::fault::Fault;
use crate::home::Home;
use crate::json::door::{DoorFile, FILE, door_parsed, door_printed};

pub const DOOR: &str = FILE;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Door {
    pub address: String,
    pub token: String,
}

fn heard(home: &Home) -> Result<Option<Door>, Fault> {
    let Some(bytes) = home.get(DOOR)? else { return Ok(None) };
    let file = door_parsed(&bytes)?;
    Ok(Some(Door { address: file.address, token: file.token }))
}

#[must_use]
pub fn found(home: &Home) -> Option<Door> {
    heard(home).ok().flatten()
}

pub fn announce(home: &Home, door: &Door) -> Result<(), Fault> {
    let file = DoorFile { address: door.address.clone(), token: door.token.clone() };
    home.put(DOOR, &door_printed(&file)?)
}

pub fn withdraw(home: &Home, door: &Door) -> Result<(), Fault> {
    if found(home).as_ref() == Some(door) { home.remove(DOOR) } else { Ok(()) }
}
