use std::time::Duration;

use sift_store::failure::Failure;
use sift_store::lock::Lock;

use crate::config::Secret;
use crate::fault::Fault;
use crate::home::{DOORLESS, HOME_LOCK, Home};
use crate::json::door::{DoorFile, FILE, door_parsed, door_printed};

pub const DOOR: &str = FILE;
const VACATING: Duration = Duration::from_secs(15);
const VACATING_POLL: Duration = Duration::from_millis(50);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Door {
    pub address: String,
    pub token: Secret,
    pub mark: Option<String>,
}

fn heard(home: &Home) -> Result<Option<Door>, Fault> {
    let Some(bytes) = home.get(DOOR)? else { return Ok(None) };
    let file = door_parsed(&bytes)?;
    Ok(Some(Door { address: file.address, token: Secret::new(file.token), mark: file.mark }))
}

#[must_use]
pub fn found(home: &Home) -> Option<Door> {
    heard(home).ok().flatten()
}

pub fn withheld(home: &Home) -> Result<bool, Fault> {
    if !home.folder.is_file() && home.folder.join(HOME_LOCK).try_exists().is_ok_and(|there| !there) {
        return Ok(false);
    }
    match Lock::hold(&home.folder) {
        Ok(_free) => Ok(false),
        Err(Failure::Owned(_)) => Ok(true),
        Err(failure) => Err(failure.into()),
    }
}

pub fn vacated(home: &Home) -> Result<Lock, Failure> {
    let begun = home.clock.now();
    loop {
        match Lock::hold(&home.folder) {
            Err(Failure::Owned(_)) if found(home).is_none() && home.clock.now().since(begun) < VACATING => {
                home.clock.rest(VACATING_POLL);
            }
            held => return held,
        }
    }
}

pub fn announce(home: &Home, door: &Door) -> Result<(), Fault> {
    let Door { address, token, mark } = door.clone();
    let file = DoorFile { address, token: token.as_str().to_owned(), mark };
    home.put(DOOR, &door_printed(&file))
}

pub fn withdraw(home: &Home, door: &Door) -> Result<(), Fault> {
    if found(home).as_ref() == Some(door) { home.remove(DOOR) } else { Ok(()) }
}

pub fn confide(home: &Home, reason: &str) -> Result<(), Fault> {
    home.put(DOORLESS, reason.as_bytes())
}

pub fn reason_left(home: &Home) -> Result<Option<String>, Fault> {
    Ok(home.get(DOORLESS)?.map(|reason| String::from_utf8_lossy(&reason).into_owned()))
}

pub fn forget_reason(home: &Home) -> Result<(), Fault> {
    home.remove(DOORLESS)
}
