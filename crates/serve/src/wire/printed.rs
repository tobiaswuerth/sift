use serde::ser::{Serialize, SerializeMap, Serializer};
use sift_engine::reply::Reply;

use crate::wire::replies::pretty;

struct NoticeEntry {
    key: &'static str,
    value: Option<String>,
}

#[derive(Default)]
pub struct Notice {
    entries: Vec<NoticeEntry>,
}

impl Notice {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn with(mut self, key: &'static str, value: Option<&str>) -> Self {
        self.entries.push(NoticeEntry { key, value: value.map(str::to_owned) });
        self
    }

    #[must_use]
    pub fn shown(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|error| format!("the notice cannot be shown: {error}"))
    }
}

impl Serialize for Notice {
    fn serialize<S: Serializer>(&self, taker: S) -> Result<S::Ok, S::Error> {
        let mut map = taker.serialize_map(Some(self.entries.len()))?;
        for entry in &self.entries {
            map.serialize_entry(entry.key, &entry.value)?;
        }
        map.end()
    }
}

#[must_use]
pub fn shown(reply: &Reply) -> String {
    pretty(reply).unwrap_or_else(|fault| fault.to_string())
}
