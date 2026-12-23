use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::fault::Fault;

pub(crate) const FILE: &str = "door.json";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DoorFile {
    pub(crate) address: String,
    pub(crate) token: String,
    #[serde(default)]
    pub(crate) mark: Option<String>,
}

pub(crate) fn door_parsed(bytes: &[u8]) -> Result<DoorFile, Fault> {
    serde_json::from_slice(bytes).map_err(|error| Fault::Refused(format!("is not a sift door: {error}")))
}

pub(crate) fn door_printed(file: &DoorFile) -> Vec<u8> {
    json!(file).to_string().into_bytes()
}
