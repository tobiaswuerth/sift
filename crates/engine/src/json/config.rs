use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::json;
use sift_encode::worker::WorkerDevice;

use crate::config::{Config, Origin, Remote, Secret, WorkerAt, check_name};
use crate::fault::Fault;

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    worker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ranker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ranker_worker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    listen: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    runtime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device: Option<String>,
    #[serde(default)]
    collections: BTreeMap<String, OriginFile>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct OriginFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    remote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    collection: Option<String>,
}

fn filled(given: Option<String>, key: &str) -> Result<Option<String>, Fault> {
    match given {
        Some(text) if text.is_empty() => Err(Fault::Refused(format!("`{key}` must not be empty"))),
        kept => Ok(kept),
    }
}

fn origin(name: &str, file: OriginFile) -> Result<Origin, Fault> {
    let at = format!("collection `{name}`");
    if let Some(folder) = filled(file.folder, "folder")? {
        let mixed = [("remote", &file.remote), ("token", &file.token), ("collection", &file.collection)];
        if let Some((key, _)) = mixed.iter().find(|(_, given)| given.is_some()) {
            return Err(Fault::Refused(format!("{at} holds `folder` and `{key}`: give folder, or remote and token")));
        }
        return Ok(Origin::Folder(PathBuf::from(folder)));
    }
    let wanted = |given: Option<String>, key: &str| {
        filled(given, key)?
            .ok_or_else(|| Fault::Refused(format!("{at} lacks `{key}`: give folder, or remote and token")))
    };
    let address = wanted(file.remote, "remote")?;
    let token = Secret::new(wanted(file.token, "token")?);
    let collection = filled(file.collection, "collection")?.unwrap_or_else(|| name.to_owned());
    check_name(&collection)?;
    Ok(Origin::Remote(Remote { address, token, collection }))
}

fn device(given: Option<String>) -> Result<Option<WorkerDevice>, Fault> {
    given
        .map(|text| {
            WorkerDevice::parse(&text)
                .ok_or_else(|| Fault::Refused(format!("`{text}` is not a device: give auto, gpu or cpu")))
        })
        .transpose()
}

pub(crate) fn parsed(bytes: &[u8]) -> Result<Config, Fault> {
    let file: ConfigFile = serde_json::from_slice(bytes)
        .map_err(|error| Fault::Refused(format!("is not a sift configuration: {error}")))?;
    let mut collections = BTreeMap::new();
    for (name, entry) in file.collections {
        check_name(&name)?;
        let origin = origin(&name, entry)?;
        collections.insert(name, origin);
    }
    Ok(Config {
        model: filled(file.model, "model")?.map(PathBuf::from),
        worker: filled(file.worker, "worker")?.as_deref().map(WorkerAt::parse).transpose()?,
        ranker: filled(file.ranker, "ranker")?.map(PathBuf::from),
        ranker_worker: filled(file.ranker_worker, "ranker_worker")?.as_deref().map(WorkerAt::parse).transpose()?,
        listen: filled(file.listen, "listen")?,
        token: filled(file.token, "token")?.map(Secret::new),
        runtime: filled(file.runtime, "runtime")?.map(PathBuf::from),
        device: device(filled(file.device, "device")?)?,
        collections,
    })
}

fn written(origin: &Origin) -> OriginFile {
    match origin {
        Origin::Folder(folder) => {
            OriginFile { folder: Some(folder.to_string_lossy().into_owned()), ..OriginFile::default() }
        }
        Origin::Remote(remote) => OriginFile {
            remote: Some(remote.address.clone()),
            token: Some(remote.token.as_str().to_owned()),
            collection: Some(remote.collection.clone()),
            ..OriginFile::default()
        },
    }
}

pub(crate) fn printed(config: &Config) -> Vec<u8> {
    let file = ConfigFile {
        model: config.model.as_ref().map(|model| model.to_string_lossy().into_owned()),
        worker: config.worker.as_ref().map(WorkerAt::written),
        ranker: config.ranker.as_ref().map(|ranker| ranker.to_string_lossy().into_owned()),
        ranker_worker: config.ranker_worker.as_ref().map(WorkerAt::written),
        listen: config.listen.clone(),
        token: config.token.as_ref().map(|token| token.as_str().to_owned()),
        runtime: config.runtime.as_ref().map(|runtime| runtime.to_string_lossy().into_owned()),
        device: config.device.map(|device| device.written().to_owned()),
        collections: config.collections.iter().map(|(name, origin)| (name.clone(), written(origin))).collect(),
    };
    format!("{:#}\n", json!(file)).into_bytes()
}
