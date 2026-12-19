use serde::{Deserialize, Serialize};

use crate::fault::Fault;

pub(crate) const FILE: &str = "door.json";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DoorFile {
    pub(crate) address: String,
    pub(crate) token: String,
}

pub(crate) fn door_parsed(bytes: &[u8]) -> Result<DoorFile, Fault> {
    serde_json::from_slice(bytes).map_err(|error| Fault::Refused(format!("is not a sift door: {error}")))
}

pub(crate) fn door_printed(file: &DoorFile) -> Result<Vec<u8>, Fault> {
    serde_json::to_vec(file).map_err(|error| Fault::Failed(format!("the door file cannot be written: {error}")))
}
