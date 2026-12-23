use std::fmt;

use serde_json::{Map, Value};
use sift_core::fields::{FieldValue, HeldFields};

pub struct Record {
    pub id: String,
    pub title: String,
    pub text: String,
    pub fields: Vec<FieldValue>,
    pub dropped: u64,
    pub first_dropped: Option<String>,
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
    let held = scalars(fields, &text).held;
    let (dropped, first_dropped) = (held.dropped(), held.first_dropped().map(str::to_owned));
    Ok(Record { id, title, fields: held.into_values(), text, dropped, first_dropped })
}

#[derive(Default)]
struct GatheredFields {
    held: HeldFields,
}

impl GatheredFields {
    fn attach(&mut self, name: &str, value: &Value) {
        match value {
            Value::String(text) => self.held.hold(name, text),
            Value::Number(number) => self.held.hold(name, &number.to_string()),
            Value::Bool(flag) => self.held.hold(name, &flag.to_string()),
            Value::Null => self.held.leave_out(name),
            Value::Array(items) => self.attach_all(name, items),
            Value::Object(map) => self.attach_object(name, map),
        }
    }

    fn attach_all(&mut self, name: &str, items: &[Value]) {
        if items.is_empty() {
            self.held.leave_out(name);
            return;
        }
        for item in items {
            self.attach(name, item);
        }
    }

    fn attach_object(&mut self, name: &str, map: &Map<String, Value>) {
        if map.is_empty() {
            self.held.leave_out(name);
            return;
        }
        for (key, value) in map {
            self.attach(&dotted(name, key), value);
        }
    }
}

fn dotted(name: &str, key: &str) -> String {
    format!("{name}.{key}")
}

fn scalars(fields: &Map<String, Value>, text: &str) -> GatheredFields {
    let mut gathered = GatheredFields::default();
    for (key, value) in fields {
        if matches!(value, Value::String(held) if held == text) {
            continue;
        }
        gathered.attach(key, value);
    }
    gathered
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
            let parts: Vec<&str> = parts.iter().flat_map(strings).filter(|text| !text.trim().is_empty()).collect();
            (!parts.is_empty()).then(|| parts.join("\n\n"))
        }
        Value::String(_) | Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) => None,
    }
}

fn strings(value: &Value) -> Vec<&str> {
    match value {
        Value::String(text) => vec![text.as_str()],
        Value::Array(parts) => parts.iter().flat_map(strings).collect(),
        Value::Object(map) => map.values().flat_map(strings).collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) => Vec::new(),
    }
}

fn longest(fields: &Map<String, Value>) -> Option<String> {
    let named = |key: &String| IDS.contains(&key.as_str()) || TITLES.contains(&key.as_str());
    let texts = fields.iter().filter(|(key, _)| !named(key)).flat_map(|(_, value)| strings(value));
    texts.filter(|text| !text.trim().is_empty()).max_by_key(|text| text.len()).map(str::to_owned)
}
