use std::fmt;

use serde_json::{Map, Value};
use sift_core::fields::FieldValue;
use sift_core::fields::keep;

pub struct Record {
    pub id: String,
    pub title: String,
    pub text: String,
    pub fields: Vec<FieldValue>,
}

const IDS: &[&str] = &["id", "_id"];
const TITLES: &[&str] = &["title", "name", "headline", "subject"];
const TEXTS: &[&str] = &["text", "content", "body", "abstract", "description", "summary"];

#[derive(Debug, PartialEq, Eq)]
pub enum Unread {
    NotJson(String),
    NotObject,
    NoText,
}

impl fmt::Display for Unread {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotJson(error) => write!(shown, "is not JSON: {error}"),
            Self::NotObject => shown.write_str("is not a JSON object"),
            Self::NoText => shown.write_str("has no text"),
        }
    }
}

pub fn record(line: &[u8], number: u64) -> Result<Record, Unread> {
    let parsed = serde_json::from_slice::<Value>(line.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(line));
    let parsed = parsed.map_err(|error| Unread::NotJson(error.to_string()))?;
    let fields = parsed.as_object().ok_or(Unread::NotObject)?;
    let id = IDS.iter().find_map(|key| named(fields.get(*key)?)).unwrap_or_else(|| number.to_string());
    let title = TITLES.iter().find_map(|key| fields.get(*key)?.as_str()).unwrap_or_default().to_owned();
    let text = TEXTS.iter().find_map(|key| prose(fields.get(*key)?)).or_else(|| longest(fields));
    let text = text.or_else(|| (!title.trim().is_empty()).then(String::new));
    let text = text.ok_or(Unread::NoText)?;
    Ok(Record { id, title, fields: scalars(fields, &text), text })
}

fn scalars(fields: &Map<String, Value>, text: &str) -> Vec<FieldValue> {
    let mut found = Vec::new();
    for (key, value) in fields {
        let listed = match value {
            Value::Array(items) => items.iter().collect(),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_) => vec![value],
        };
        for item in listed {
            match item {
                Value::String(held) if held != text => keep(&mut found, key, held),
                Value::Number(number) => keep(&mut found, key, &number.to_string()),
                Value::Bool(flag) => keep(&mut found, key, &flag.to_string()),
                Value::String(_) | Value::Null | Value::Array(_) | Value::Object(_) => {}
            }
        }
    }
    found
}

fn named(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.trim().is_empty() => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::String(_) | Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => None,
    }
}

fn prose(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.trim().is_empty() => Some(text.clone()),
        Value::Array(parts) => {
            let parts: Vec<&str> = parts.iter().filter_map(Value::as_str).collect();
            (!parts.is_empty()).then(|| parts.join("\n\n"))
        }
        Value::String(_) | Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) => None,
    }
}

fn longest(fields: &Map<String, Value>) -> Option<String> {
    let named = |key: &String| IDS.contains(&key.as_str()) || TITLES.contains(&key.as_str());
    let texts = fields.iter().filter(|(key, _)| !named(key)).filter_map(|(_, value)| value.as_str());
    texts.filter(|text| !text.trim().is_empty()).max_by_key(|text| text.len()).map(str::to_owned)
}
