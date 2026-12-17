use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{Map, Value, json};

use crate::door::Door;
use crate::home::{Config, Remote, Source, named};
use crate::json::{keyed, word};

const KEYS: [&str; 5] = ["model", "worker", "listen", "token", "collections"];
const FOLDER: [&str; 1] = ["folder"];
const REMOTE: [&str; 3] = ["remote", "token", "collection"];

pub(crate) fn parsed(bytes: &[u8]) -> Result<Config, String> {
    let value: Value = serde_json::from_slice(bytes).map_err(|error| format!("is not JSON: {error}"))?;
    let object = keyed(&value, &KEYS, "the file")?;
    let mut config = Config {
        model: text(object, "model")?.map(PathBuf::from),
        worker: text(object, "worker")?,
        listen: text(object, "listen")?,
        token: text(object, "token")?,
        collections: BTreeMap::new(),
    };
    let listed = object.get("collections").map(|listed| listed.as_object().ok_or("`collections` is not an object"));
    for (name, entry) in listed.transpose()?.into_iter().flatten() {
        named(name)?;
        config.collections.insert(name.clone(), source(name, entry)?);
    }
    Ok(config)
}

fn source(name: &str, entry: &Value) -> Result<Source, String> {
    let at = format!("collection `{name}`");
    let object = entry.as_object().ok_or_else(|| format!("{at} is not an object"))?;
    if object.contains_key("folder") {
        keyed(entry, &FOLDER, &at)?;
        let folder = text(object, "folder")?.ok_or_else(|| format!("{at} names no folder"))?;
        return Ok(Source::Folder(PathBuf::from(folder)));
    }
    keyed(entry, &REMOTE, &at)?;
    let wanted =
        |key: &str| text(object, key)?.ok_or_else(|| format!("{at} lacks `{key}`: give folder, or remote and token"));
    let collection = text(object, "collection")?.unwrap_or_else(|| name.to_owned());
    named(&collection)?;
    Ok(Source::Remote(Remote { address: wanted("remote")?, token: wanted("token")?, collection }))
}

fn text(object: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match word(object, key)? {
        Some(text) if text.is_empty() => Err(format!("`{key}` must not be empty")),
        found => Ok(found),
    }
}

pub(crate) fn printed(config: &Config) -> Vec<u8> {
    let mut collections = Map::new();
    for (name, source) in &config.collections {
        let entry = match source {
            Source::Folder(folder) => json!({ "folder": folder.to_string_lossy() }),
            Source::Remote(remote) => {
                json!({ "remote": remote.address, "token": remote.token, "collection": remote.collection })
            }
        };
        collections.insert(name.clone(), entry);
    }
    let mut object = Map::new();
    let fields = [
        ("model", config.model.as_ref().map(|model| model.to_string_lossy().into_owned())),
        ("worker", config.worker.clone()),
        ("listen", config.listen.clone()),
        ("token", config.token.clone()),
    ];
    for (key, value) in fields {
        if let Some(value) = value {
            object.insert(key.to_owned(), Value::String(value));
        }
    }
    object.insert("collections".to_owned(), Value::Object(collections));
    let mut bytes = serde_json::to_vec_pretty(&Value::Object(object)).unwrap_or_default();
    bytes.push(b'\n');
    bytes
}

pub(crate) fn door_parsed(bytes: &[u8]) -> Option<Door> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let object = keyed(&value, &["address", "token"], "the door").ok()?;
    Some(Door { address: word(object, "address").ok()??, token: word(object, "token").ok()?? })
}

pub(crate) fn door_printed(door: &Door) -> Vec<u8> {
    json!({ "address": door.address, "token": door.token }).to_string().into_bytes()
}
