use std::collections::BTreeMap;

use serde::ser::{Serialize, SerializeMap, Serializer};
use serde_json::json;
use sift_engine::access::Credential;
use sift_engine::reply::Reply;
use sift_engine::settings::table::InForce;
use sift_engine::tokens::Minted;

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

#[must_use]
pub fn token_added(name: &str, minted: &Minted) -> String {
    let grant = minted.credential.grant();
    format!(
        "{:#}",
        json!({
            "name": name,
            "token": minted.secret.as_str(),
            "collections": grant.collections(),
            "rights": grant.rights().words(),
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
                "collections": token.grant().collections(),
                "rights": token.grant().rights().words(),
            })
        })
        .collect();
    format!("{:#}", json!({ "tokens": listed }))
}

#[must_use]
pub fn token_withdrawn(name: &str) -> String {
    format!("{:#}", json!({ "withdrawn": name }))
}

#[must_use]
pub fn settings(file: &str, held: &[InForce]) -> String {
    let listed: Vec<_> = held
        .iter()
        .map(|one| json!({ "key": one.key, "value": one.value, "default": one.default, "about": one.about }))
        .collect();
    format!("{:#}", json!({ "file": file, "settings": listed }))
}
