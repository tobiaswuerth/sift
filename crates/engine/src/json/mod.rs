pub(crate) mod config;

use serde_json::{Map, Value};

use crate::fault::Fault;

pub fn keyed<'a>(value: &'a Value, keys: &[&str], at: &str) -> Result<&'a Map<String, Value>, Fault> {
    let object = value.as_object().ok_or_else(|| Fault::Refused(format!("{at} is not an object")))?;
    match object.keys().find(|key| !keys.contains(&key.as_str())) {
        Some(key) if keys.is_empty() => {
            Err(Fault::Refused(format!("{at} holds the unknown key `{key}`: it takes no keys")))
        }
        Some(key) => {
            Err(Fault::Refused(format!("{at} holds the unknown key `{key}`: the keys are {}", keys.join(", "))))
        }
        None => Ok(object),
    }
}

pub fn texts(object: &Map<String, Value>, key: &str) -> Result<Vec<String>, Fault> {
    let listed = || Fault::Refused(format!("`{key}` must be a text or a list of texts"));
    match object.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(text)) => Ok(vec![text.clone()]),
        Some(Value::Array(items)) => {
            items.iter().map(|item| item.as_str().map(str::to_owned).ok_or_else(listed)).collect()
        }
        Some(_) => Err(listed()),
    }
}

pub fn number(object: &Map<String, Value>, key: &str, most: u64) -> Result<Option<u64>, Fault> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => match value.as_u64() {
            Some(found) if found <= most => Ok(Some(found)),
            _ => Err(Fault::Refused(format!("`{key}` must be a whole number from 0 to {most}"))),
        },
    }
}

pub fn flag(object: &Map<String, Value>, key: &str) -> Result<bool, Fault> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(_) => Err(Fault::Refused(format!("`{key}` must be true or false"))),
    }
}

pub fn word(object: &Map<String, Value>, key: &str) -> Result<Option<String>, Fault> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(Fault::Refused(format!("`{key}` must be a text"))),
    }
}
