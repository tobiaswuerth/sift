pub(crate) mod calls;
pub(crate) mod config;
pub(crate) mod replies;
pub(crate) mod rpc;

use serde_json::{Map, Value};

pub(crate) fn keyed<'a>(value: &'a Value, keys: &[&str], at: &str) -> Result<&'a Map<String, Value>, String> {
    let object = value.as_object().ok_or_else(|| format!("{at} is not an object"))?;
    match object.keys().find(|key| !keys.contains(&key.as_str())) {
        Some(key) if keys.is_empty() => Err(format!("{at} holds the unknown key `{key}`: it takes no keys")),
        Some(key) => Err(format!("{at} holds the unknown key `{key}`: the keys are {}", keys.join(", "))),
        None => Ok(object),
    }
}

pub(crate) fn texts(object: &Map<String, Value>, key: &str) -> Result<Vec<String>, String> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(text)) => Ok(vec![text.clone()]),
        Some(Value::Array(items)) => {
            items.iter().map(|item| item.as_str().map(str::to_owned).ok_or_else(|| listed(key))).collect()
        }
        Some(_) => Err(listed(key)),
    }
}

fn listed(key: &str) -> String {
    format!("`{key}` must be a text or a list of texts")
}

pub(crate) fn number(object: &Map<String, Value>, key: &str, most: u64) -> Result<Option<u64>, String> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => match value.as_u64() {
            Some(found) if found <= most => Ok(Some(found)),
            _ => Err(format!("`{key}` must be a whole number from 0 to {most}")),
        },
    }
}

pub(crate) fn flag(object: &Map<String, Value>, key: &str) -> Result<bool, String> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(_) => Err(format!("`{key}` must be true or false")),
    }
}

pub(crate) fn word(object: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("`{key}` must be a text")),
    }
}

#[must_use]
pub fn pretty(body: &[u8]) -> String {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|value| serde_json::to_string_pretty(&value).ok())
        .unwrap_or_else(|| String::from_utf8_lossy(body).into_owned())
}

#[must_use]
pub fn object(pairs: &[(&str, Option<&str>)]) -> String {
    let mut object = Map::new();
    for (key, value) in pairs {
        object.insert((*key).to_owned(), value.map_or(Value::Null, |value| Value::String(value.to_owned())));
    }
    serde_json::to_string_pretty(&Value::Object(object)).unwrap_or_default()
}

#[must_use]
pub fn faulted(body: &[u8]) -> bool {
    let value: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    if value.get("failed").and_then(Value::as_array).is_some_and(|failed| !failed.is_empty()) {
        return true;
    }
    let synced = value.get("synced").and_then(Value::as_array).into_iter().flatten();
    synced.into_iter().any(|synced| {
        let failed = synced.get("failed").and_then(Value::as_array).is_some_and(|failed| !failed.is_empty());
        failed || synced.get("fault").is_some_and(|fault| !fault.is_null())
    })
}
