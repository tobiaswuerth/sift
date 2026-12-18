use crate::fault::Fault;
use crate::home::Home;
use crate::json::config::{door_parsed, door_printed};

pub const DOOR: &str = "door.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Door {
    pub address: String,
    pub token: String,
}

#[must_use]
pub fn found(home: &Home) -> Option<Door> {
    home.get(DOOR).ok().flatten().and_then(|bytes| door_parsed(&bytes))
}

pub fn announce(home: &Home, door: &Door) -> Result<(), Fault> {
    home.put(DOOR, &door_printed(door))
}

pub fn withdraw(home: &Home, door: &Door) -> Result<(), Fault> {
    if found(home).as_ref() == Some(door) { home.remove(DOOR) } else { Ok(()) }
}
