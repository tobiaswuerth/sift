use crate::home::Home;
use crate::json::config::{door_parsed, door_printed};

pub const DOOR: &str = "door.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Door {
    pub address: String,
    pub token: String,
}

pub(crate) fn found(home: &Home) -> Option<Door> {
    home.get(DOOR).ok().flatten().and_then(|bytes| door_parsed(&bytes))
}

pub(crate) fn opened(home: &Home, door: &Door) -> Result<(), String> {
    home.put(DOOR, &door_printed(door))
}

pub(crate) fn closed(home: &Home, door: &Door) -> Result<(), String> {
    if found(home).as_ref() == Some(door) { home.drop_file(DOOR) } else { Ok(()) }
}

pub fn token() -> Result<String, String> {
    token_from(getrandom::fill)
}

/// A token of 48 hexadecimal digits made from the bytes `fill` provides; a failure of `fill` is told as advice.
pub fn token_from<E: std::fmt::Display>(fill: impl FnOnce(&mut [u8]) -> Result<(), E>) -> Result<String, String> {
    let mut bytes = [0_u8; 24];
    fill(&mut bytes).map_err(|error| format!("no random token could be made: {error}"))?;
    let digits = bytes.iter().flat_map(|byte| [byte >> 4, byte & 15]);
    Ok(digits.filter_map(|digit| char::from_digit(u32::from(digit), 16)).collect())
}
