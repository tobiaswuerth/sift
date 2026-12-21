use std::collections::BTreeMap;

use serde::ser::{Serialize, SerializeMap, Serializer};
use serde_json::json;
use sift_engine::access::{Credential, Rights};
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

fn rights(granted: Rights) -> Vec<&'static str> {
    if granted.sync { vec!["search", "read", "sync"] } else { vec!["search", "read"] }
}

#[must_use]
pub fn token_added(name: &str, secret: &str, token: &Credential) -> String {
    format!(
        "{:#}",
        json!({
            "name": name,
            "token": secret,
            "collections": token.collections,
            "rights": rights(token.rights),
        })
    )
}

#[must_use]
pub fn token_list(tokens: &BTreeMap<String, Credential>) -> String {
    let listed: Vec<_> = tokens
        .iter()
        .map(|(name, token)| {
            json!({
                "name": name,
                "collections": token.collections,
                "rights": rights(token.rights),
            })
        })
        .collect();
    format!("{:#}", json!({ "tokens": listed }))
}

#[must_use]
pub fn token_withdrawn(name: &str) -> String {
    format!("{:#}", json!({ "withdrawn": name }))
}
