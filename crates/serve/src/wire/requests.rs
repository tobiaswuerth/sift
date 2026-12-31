use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sift_core::num::{far, wide};
use sift_engine::call::{AnswerTime, Call, DEFAULT_SIZE, MOST_PATIENCE, Reading, Searched, Syncing, View};
use sift_engine::fault::Fault;
use sift_search::answer::MOST_SIZE;

use crate::wire::texts::{listed, switch, texts};

const LOAD_PATIENCE: Duration = Duration::from_secs(50);
const ONCE_DONE: &str = "done";
pub(crate) const ANSWER_HEADER: &str = "sift-answer";
const CALLS: &str = "search, read, collections, sync, load, status and stop";
const EMPTY: &[u8] = b"{}";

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
    #[serde(deserialize_with = "switch")]
    compact: bool,
    #[serde(deserialize_with = "texts", serialize_with = "listed")]
    fields: Vec<String>,
    #[serde(deserialize_with = "switch", skip_serializing_if = "std::ops::Not::not")]
    timed: bool,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct ReadBody {
    #[serde(deserialize_with = "texts", serialize_with = "listed")]
    pointers: Vec<String>,
    size: Option<u64>,
    #[serde(deserialize_with = "switch")]
    outline: bool,
    find: Option<String>,
    #[serde(deserialize_with = "texts", serialize_with = "listed")]
    fields: Vec<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct LoadBody {
    patience_s: Option<u64>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct SyncBody {
    #[serde(deserialize_with = "texts", serialize_with = "listed")]
    collections: Vec<String>,
}

fn bounded(found: Option<u64>, key: &str, most: u64) -> Result<Option<u64>, Fault> {
    match found {
        Some(number) if number > most => {
            Err(Fault::Misasked(format!("`{key}` must be a whole number from 0 to {most}")))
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
        Ok(Self::Search(Searched {
            queries: body.query,
            filter: body.filter.filter(|filter| !filter.trim().is_empty()),
            collections: body.collections,
            size: sized(body.size)?,
            compact: body.compact,
            fields: body.fields,
            timed: body.timed,
        }))
    }
}

impl TryFrom<ReadBody> for Call {
    type Error = Fault;

    fn try_from(body: ReadBody) -> Result<Self, Fault> {
        let shape = match (body.outline, body.find) {
            (true, Some(_)) => return Err(Fault::Misasked("give `outline` or `find`, not both".to_owned())),
            (true, None) => View::Outline,
            (false, Some(text)) => View::Find(text),
            (false, None) => View::Lines,
        };
        Ok(Self::Read(Reading { pointers: body.pointers, size: sized(body.size)?, shape, fields: body.fields }))
    }
}

impl From<SyncBody> for Call {
    fn from(body: SyncBody) -> Self {
        Self::Sync(Syncing { collections: body.collections, answer: None })
    }
}

pub(crate) fn answer_said(call: &Call) -> Option<String> {
    let Call::Sync(Syncing { answer: Some(answer), .. }) = call else { return None };
    Some(match answer {
        AnswerTime::Within(span) => span.as_secs().to_string(),
        AnswerTime::OnceDone => ONCE_DONE.to_owned(),
    })
}

fn answer_time(said: &str) -> Result<AnswerTime, Fault> {
    if said == ONCE_DONE {
        return Ok(AnswerTime::OnceDone);
    }
    let unknown = |_| Fault::Misasked(format!("`{ANSWER_HEADER}` is `{said}`: give whole seconds, or `{ONCE_DONE}`"));
    let seconds = said.parse().map_err(unknown)?;
    bounded(Some(seconds), ANSWER_HEADER, MOST_PATIENCE.as_secs())?;
    Ok(AnswerTime::Within(Duration::from_secs(seconds)))
}

pub(crate) fn answering(call: Call, said: Option<&str>) -> Result<Call, Fault> {
    match (call, said) {
        (Call::Sync(syncing), Some(said)) => Ok(Call::Sync(Syncing { answer: Some(answer_time(said)?), ..syncing })),
        (call, _) => Ok(call),
    }
}

fn patient(seconds: Option<u64>) -> Result<Duration, Fault> {
    let bound = bounded(seconds, "patience_s", MOST_PATIENCE.as_secs())?;
    Ok(bound.map_or(LOAD_PATIENCE, Duration::from_secs))
}

fn object(name: &str, value: Value) -> Result<Map<String, Value>, Fault> {
    match value {
        Value::Object(map) => Ok(map),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Err(Fault::Misasked(format!("the {name} request is not an object")))
        }
    }
}

fn body<T: DeserializeOwned>(name: &str, value: Value) -> Result<T, Fault> {
    let map = object(name, value)?;
    serde_json::from_value(Value::Object(map))
        .map_err(|error| Fault::Misasked(format!("the {name} request is refused: {error}")))
}

fn keyless(name: &str, value: Value) -> Result<(), Fault> {
    let map = object(name, value)?;
    let unknown =
        |key: &String| Fault::Misasked(format!("the {name} request holds the unknown key `{key}`: it takes no keys"));
    map.keys().next().map_or(Ok(()), |key| Err(unknown(key)))
}

pub(crate) fn called(name: &str, value: Value) -> Result<Call, Fault> {
    match name {
        "search" => body::<SearchBody>(name, value)?.try_into(),
        "read" => body::<ReadBody>(name, value)?.try_into(),
        "sync" => body::<SyncBody>(name, value).map(Call::from),
        "load" => patient(body::<LoadBody>(name, value)?.patience_s).map(Call::Load),
        "collections" => keyless(name, value).map(|()| Call::Collections),
        "status" => keyless(name, value).map(|()| Call::Status),
        "stop" => keyless(name, value).map(|()| Call::Stop),
        other => Err(Fault::Misasked(format!("there is no call `{other}`: the calls are {CALLS}"))),
    }
}

pub(crate) fn decoded(name: &str, bytes: &[u8]) -> Result<Call, Fault> {
    let value = if bytes.iter().all(u8::is_ascii_whitespace) {
        Value::Object(serde_json::Map::new())
    } else {
        serde_json::from_slice(bytes)
            .map_err(|error| Fault::Misasked(format!("the {name} request is not JSON: {error}")))?
    };
    called(name, value)
}

pub(crate) fn encoded(call: &Call) -> Vec<u8> {
    let value = match call {
        Call::Search(searched) => json!(SearchBody {
            query: searched.queries.clone(),
            filter: searched.filter.clone(),
            collections: searched.collections.clone(),
            size: Some(wide(searched.size)),
            compact: searched.compact,
            fields: searched.fields.clone(),
            timed: searched.timed,
        }),
        Call::Read(reading) => json!(ReadBody {
            pointers: reading.pointers.clone(),
            size: Some(wide(reading.size)),
            outline: reading.shape == View::Outline,
            find: if let View::Find(text) = &reading.shape { Some(text.clone()) } else { None },
            fields: reading.fields.clone(),
        }),
        Call::Sync(syncing) => json!(SyncBody { collections: syncing.collections.clone() }),
        Call::Load(patience) => json!(LoadBody { patience_s: Some(patience.as_secs()) }),
        Call::Collections | Call::Status | Call::Stop => return EMPTY.to_vec(),
    };
    value.to_string().into_bytes()
}
