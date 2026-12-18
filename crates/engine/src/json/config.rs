use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{Map, Value, json};

use crate::config::{Config, Origin, Remote, WorkerAt, check_name};
use crate::door::Door;
use crate::fault::Fault;
use crate::json::{keyed, word};

const CONFIG_KEYS: [&str; 6] = ["model", "worker", "ranker", "listen", "token", "collections"];
const FOLDER: [&str; 1] = ["folder"];
const REMOTE: [&str; 3] = ["remote", "token", "collection"];

pub(crate) fn parsed(bytes: &[u8]) -> Result<Config, Fault> {
    let value: Value =
        serde_json::from_slice(bytes).map_err(|error| Fault::Refused(format!("is not JSON: {error}")))?;
    let object = keyed(&value, &CONFIG_KEYS, "the file")?;
    let mut config = Config {
        model: text(object, "model")?.map(PathBuf::from),
        worker: text(object, "worker")?.as_deref().map(WorkerAt::parse).transpose()?,
        ranker: text(object, "ranker")?.map(PathBuf::from),
        listen: text(object, "listen")?,
        token: text(object, "token")?,
        collections: BTreeMap::new(),
    };
    let listed = match object.get("collections") {
        None => None,
        Some(listed) => {
            Some(listed.as_object().ok_or_else(|| Fault::Refused("`collections` is not an object".to_owned()))?)
        }
    };
    for (name, entry) in listed.into_iter().flatten() {
        check_name(name)?;
        config.collections.insert(name.clone(), origin(name, entry)?);
    }
    Ok(config)
}

fn origin(name: &str, entry: &Value) -> Result<Origin, Fault> {
    let at = format!("collection `{name}`");
    let object = entry.as_object().ok_or_else(|| Fault::Refused(format!("{at} is not an object")))?;
    if object.contains_key("folder") {
        keyed(entry, &FOLDER, &at)?;
        let folder = text(object, "folder")?.ok_or_else(|| Fault::Refused(format!("{at} names no folder")))?;
        return Ok(Origin::Folder(PathBuf::from(folder)));
    }
    keyed(entry, &REMOTE, &at)?;
    let wanted = |key: &str| {
        let lacking = || Fault::Refused(format!("{at} lacks `{key}`: give folder, or remote and token"));
        text(object, key)?.ok_or_else(lacking)
    };
    let collection = text(object, "collection")?.unwrap_or_else(|| name.to_owned());
    check_name(&collection)?;
    Ok(Origin::Remote(Remote { address: wanted("remote")?, token: wanted("token")?, collection }))
}

fn text(object: &Map<String, Value>, key: &str) -> Result<Option<String>, Fault> {
    match word(object, key)? {
        Some(text) if text.is_empty() => Err(Fault::Refused(format!("`{key}` must not be empty"))),
        found => Ok(found),
    }
}

pub(crate) fn printed(config: &Config) -> Vec<u8> {
    let mut collections = Map::new();
    for (name, origin) in &config.collections {
        let entry = match origin {
            Origin::Folder(folder) => json!({ "folder": folder.to_string_lossy() }),
            Origin::Remote(remote) => {
                json!({ "remote": remote.address, "token": remote.token, "collection": remote.collection })
            }
        };
        collections.insert(name.clone(), entry);
    }
    let mut object = Map::new();
    let fields = [
        ("model", config.model.as_ref().map(|model| model.to_string_lossy().into_owned())),
        ("worker", config.worker.as_ref().map(WorkerAt::written)),
        ("ranker", config.ranker.as_ref().map(|ranker| ranker.to_string_lossy().into_owned())),
        ("listen", config.listen.clone()),
        ("token", config.token.clone()),
    ];
    for (key, value) in fields {
        if let Some(value) = value {
            object.insert(key.to_owned(), Value::String(value));
        }
    }
    object.insert("collections".to_owned(), Value::Object(collections));
    format!("{:#}\n", Value::Object(object)).into_bytes()
}

pub(crate) fn door_parsed(bytes: &[u8]) -> Option<Door> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let object = keyed(&value, &["address", "token"], "the door").ok()?;
    Some(Door { address: word(object, "address").ok()??, token: word(object, "token").ok()?? })
}

pub(crate) fn door_printed(door: &Door) -> Vec<u8> {
    json!({ "address": door.address, "token": door.token }).to_string().into_bytes()
}
