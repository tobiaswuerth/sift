use serde_json::{Map, Value};

pub struct Record {
    pub id: String,
    pub title: String,
    pub text: String,
}

const IDS: &[&str] = &["id", "_id"];
const TITLES: &[&str] = &["title", "name", "headline", "subject"];
const TEXTS: &[&str] = &["text", "content", "body", "abstract", "description", "summary"];

pub fn record(line: &[u8], number: u64) -> Result<Record, String> {
    let parsed = serde_json::from_slice::<Value>(line);
    let parsed = parsed.map_err(|error| format!("line {number} is not JSON: {error}"))?;
    let fields = parsed.as_object().ok_or_else(|| format!("line {number} is not a JSON object"))?;
    let id = IDS.iter().find_map(|key| named(fields.get(*key)?)).unwrap_or_else(|| number.to_string());
    let title = TITLES.iter().find_map(|key| fields.get(*key)?.as_str()).unwrap_or_default().to_owned();
    let text = TEXTS.iter().find_map(|key| prose(fields.get(*key)?)).or_else(|| longest(fields));
    text.map(|text| Record { id, title, text }).ok_or_else(|| format!("line {number} has no text"))
}

fn named(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.trim().is_empty() => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn prose(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.trim().is_empty() => Some(text.clone()),
        Value::Array(parts) => {
            let parts: Vec<&str> = parts.iter().filter_map(Value::as_str).collect();
            (!parts.is_empty()).then(|| parts.join("\n\n"))
        }
        _ => None,
    }
}

fn longest(fields: &Map<String, Value>) -> Option<String> {
    let named = |key: &String| IDS.contains(&key.as_str()) || TITLES.contains(&key.as_str());
    let texts = fields.iter().filter(|(key, _)| !named(key)).filter_map(|(_, value)| value.as_str());
    texts.filter(|text| !text.trim().is_empty()).max_by_key(|text| text.len()).map(str::to_owned)
}
