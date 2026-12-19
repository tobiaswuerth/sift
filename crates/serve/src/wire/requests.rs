use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sift_core::num::{far, wide};
use sift_engine::call::{Call, DEFAULT_SIZE, MOST_PATIENCE, Reading, Searched, Syncing, View, Wait};
use sift_engine::fault::Fault;
use sift_search::answer::MOST_SIZE;

use crate::wire::texts::{listed, texts};

const MOST_DEADLINE_MS: u64 = 60_000;
const SYNC_PATIENCE: Duration = Duration::from_secs(50);
const CALLS: &str = "search, read, collections, sync, status and stop";

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct SearchBody {
    #[serde(deserialize_with = "texts", serialize_with = "listed")]
    query: Vec<String>,
    #[serde(rename = "where")]
    filter: Option<String>,
    #[serde(deserialize_with = "texts", serialize_with = "listed")]
    collections: Vec<String>,
    size: Option<u64>,
    compact: bool,
    #[serde(deserialize_with = "texts", serialize_with = "listed")]
    fields: Vec<String>,
    deadline_ms: Option<u64>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct ReadBody {
    #[serde(deserialize_with = "texts", serialize_with = "listed")]
    pointers: Vec<String>,
    size: Option<u64>,
    outline: bool,
    find: Option<String>,
    #[serde(deserialize_with = "texts", serialize_with = "listed")]
    fields: Vec<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum WaitWord {
    Words,
    Meaning,
    Nothing,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct SyncBody {
    #[serde(deserialize_with = "texts", serialize_with = "listed")]
    collections: Vec<String>,
    wait: Option<WaitWord>,
    patience_s: Option<u64>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EmptyBody {}

fn bounded(found: Option<u64>, key: &str, most: u64) -> Result<Option<u64>, Fault> {
    match found {
        Some(number) if number > most => {
            Err(Fault::Refused(format!("`{key}` must be a whole number from 0 to {most}")))
        }
        kept => Ok(kept),
    }
}

fn sized(size: Option<u64>) -> Result<usize, Fault> {
    Ok(bounded(size, "size", wide(MOST_SIZE))?.map_or(DEFAULT_SIZE, far))
}

impl TryFrom<SearchBody> for Call {
    type Error = Fault;

    fn try_from(body: SearchBody) -> Result<Self, Fault> {
        let deadline = bounded(body.deadline_ms, "deadline_ms", MOST_DEADLINE_MS)?.map(Duration::from_millis);
        Ok(Self::Search(Searched {
            queries: body.query,
            filter: body.filter.filter(|filter| !filter.trim().is_empty()),
            collections: body.collections,
            size: sized(body.size)?,
            compact: body.compact,
            fields: body.fields,
            deadline,
        }))
    }
}

impl TryFrom<ReadBody> for Call {
    type Error = Fault;

    fn try_from(body: ReadBody) -> Result<Self, Fault> {
        let shape = match (body.outline, body.find) {
            (true, Some(_)) => return Err(Fault::Refused("give `outline` or `find`, not both".to_owned())),
            (true, None) => View::Outline,
            (false, Some(text)) => View::Find(text),
            (false, None) => View::Lines,
        };
        Ok(Self::Read(Reading { pointers: body.pointers, size: sized(body.size)?, shape, fields: body.fields }))
    }
}

impl TryFrom<SyncBody> for Call {
    type Error = Fault;

    fn try_from(body: SyncBody) -> Result<Self, Fault> {
        let wait = match body.wait {
            None | Some(WaitWord::Words) => Wait::Words,
            Some(WaitWord::Meaning) => Wait::Meaning,
            Some(WaitWord::Nothing) => Wait::Nothing,
        };
        let patience = bounded(body.patience_s, "patience_s", MOST_PATIENCE.as_secs())?;
        let patience = patience.map_or(SYNC_PATIENCE, Duration::from_secs);
        Ok(Self::Sync(Syncing { collections: body.collections, wait, patience }))
    }
}

fn body<T: DeserializeOwned>(name: &str, value: Value) -> Result<T, Fault> {
    serde_json::from_value(value).map_err(|error| Fault::Refused(format!("the {name} request is refused: {error}")))
}

pub(crate) fn called(name: &str, value: Value) -> Result<Call, Fault> {
    match name {
        "search" => body::<SearchBody>(name, value)?.try_into(),
        "read" => body::<ReadBody>(name, value)?.try_into(),
        "sync" => body::<SyncBody>(name, value)?.try_into(),
        "collections" => body::<EmptyBody>(name, value).map(|_| Call::Collections),
        "status" => body::<EmptyBody>(name, value).map(|_| Call::Status),
        "stop" => body::<EmptyBody>(name, value).map(|_| Call::Stop),
        other => Err(Fault::Refused(format!("there is no call `{other}`: the calls are {CALLS}"))),
    }
}

pub(crate) fn decoded(name: &str, bytes: &[u8]) -> Result<Call, Fault> {
    let value = if bytes.iter().all(u8::is_ascii_whitespace) {
        Value::Object(serde_json::Map::new())
    } else {
        serde_json::from_slice(bytes)
            .map_err(|error| Fault::Refused(format!("the {name} request is not JSON: {error}")))?
    };
    called(name, value)
}

fn waited(wait: Wait) -> WaitWord {
    match wait {
        Wait::Words => WaitWord::Words,
        Wait::Meaning => WaitWord::Meaning,
        Wait::Nothing => WaitWord::Nothing,
    }
}

fn millis(span: Duration) -> u64 {
    u64::try_from(span.as_millis()).unwrap_or(u64::MAX)
}

pub(crate) fn encoded(call: &Call) -> Result<Vec<u8>, Fault> {
    let written = match call {
        Call::Search(searched) => serde_json::to_vec(&SearchBody {
            query: searched.queries.clone(),
            filter: searched.filter.clone(),
            collections: searched.collections.clone(),
            size: Some(wide(searched.size)),
            compact: searched.compact,
            fields: searched.fields.clone(),
            deadline_ms: searched.deadline.map(millis),
        }),
        Call::Read(reading) => serde_json::to_vec(&ReadBody {
            pointers: reading.pointers.clone(),
            size: Some(wide(reading.size)),
            outline: reading.shape == View::Outline,
            find: if let View::Find(text) = &reading.shape { Some(text.clone()) } else { None },
            fields: reading.fields.clone(),
        }),
        Call::Sync(syncing) => serde_json::to_vec(&SyncBody {
            collections: syncing.collections.clone(),
            wait: Some(waited(syncing.wait)),
            patience_s: Some(syncing.patience.as_secs()),
        }),
        Call::Collections | Call::Status | Call::Stop => serde_json::to_vec(&EmptyBody {}),
    };
    written.map_err(|error| Fault::Failed(format!("the call cannot be written as JSON: {error}")))
}
