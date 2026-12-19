use serde::{Deserialize, Serialize};

use crate::door::Door;
use crate::fault::Fault;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DoorFile {
    address: String,
    token: String,
}

pub(crate) fn door_parsed(bytes: &[u8]) -> Option<Door> {
    let file: DoorFile = serde_json::from_slice(bytes).ok()?;
    Some(Door { address: file.address, token: file.token })
}

pub(crate) fn door_printed(door: &Door) -> Result<Vec<u8>, Fault> {
    let file = DoorFile { address: door.address.clone(), token: door.token.clone() };
    serde_json::to_vec(&file).map_err(|error| Fault::Failed(format!("the door file cannot be written: {error}")))
}
