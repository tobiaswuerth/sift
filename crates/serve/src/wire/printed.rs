use serde::ser::{Serialize, SerializeMap, Serializer};
use serde_json::json;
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
        format!("{:#}", json!(self))
    }
}

impl Serialize for Notice {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.entries.len()))?;
        for entry in &self.entries {
            map.serialize_entry(entry.key, &entry.value)?;
        }
        map.end()
    }
}

#[must_use]
pub fn shown(reply: &Reply) -> String {
    pretty(reply)
}
