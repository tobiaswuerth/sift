use std::time::Duration;

use serde_json::{Value, json};
use sift_core::num::{far, wide};
use sift_engine::call::{Call, DEFAULT_SIZE, MOST_PATIENCE, Reading, Searched, Syncing, View, Wait};
use sift_engine::fault::Fault;
use sift_engine::json::{flag, keyed, number, texts, word};
use sift_search::answer::MOST_SIZE;

const MOST_DEADLINE: u64 = 60_000;
const SEARCH: [&str; 7] = ["query", "where", "collections", "size", "compact", "fields", "deadline_ms"];
const READ: [&str; 5] = ["pointers", "size", "outline", "find", "fields"];
const SYNC: [&str; 3] = ["collections", "wait", "patience_s"];

pub(crate) fn decoded(name: &str, body: &[u8]) -> Result<Call, Fault> {
    let value: Value = if body.iter().all(u8::is_ascii_whitespace) {
        json!({})
    } else {
        serde_json::from_slice(body).map_err(|error| Fault::Refused(format!("the request is not JSON: {error}")))?
    };
    from(name, &value)
}

pub(crate) fn from(name: &str, value: &Value) -> Result<Call, Fault> {
    let at = format!("the {name} request");
    match name {
        "search" => {
            let object = keyed(value, &SEARCH, &at)?;
            let deadline = number(object, "deadline_ms", MOST_DEADLINE)?.map(Duration::from_millis);
            Ok(Call::Search(Searched {
                queries: texts(object, "query")?,
                filter: word(object, "where")?.filter(|filter| !filter.trim().is_empty()),
                collections: texts(object, "collections")?,
                size: size(object)?,
                compact: flag(object, "compact")?,
                fields: texts(object, "fields")?,
                deadline,
            }))
        }
        "read" => {
            let object = keyed(value, &READ, &at)?;
            let shape = match (flag(object, "outline")?, word(object, "find")?) {
                (true, Some(_)) => return Err(Fault::Refused("give `outline` or `find`, not both".to_owned())),
                (true, None) => View::Outline,
                (false, Some(text)) => View::Find(text),
                (false, None) => View::Lines,
            };
            let (pointers, fields) = (texts(object, "pointers")?, texts(object, "fields")?);
            Ok(Call::Read(Reading { pointers, size: size(object)?, shape, fields }))
        }
        "sync" => {
            let object = keyed(value, &SYNC, &at)?;
            let wait = match word(object, "wait")?.as_deref() {
                None | Some("words") => Wait::Words,
                Some("meaning") => Wait::Meaning,
                Some("nothing") => Wait::Nothing,
                Some(other) => {
                    return Err(Fault::Refused(format!("`wait` is `{other}`: give words, meaning or nothing")));
                }
            };
            let patience = number(object, "patience_s", MOST_PATIENCE.as_secs())?
                .map_or(Duration::from_secs(50), Duration::from_secs);
            Ok(Call::Sync(Syncing { collections: texts(object, "collections")?, wait, patience }))
        }
        "collections" => keyed(value, &[], &at).map(|_| Call::Collections),
        "status" => keyed(value, &[], &at).map(|_| Call::Status),
        "stop" => keyed(value, &[], &at).map(|_| Call::Stop),
        other => {
            let calls = "search, read, collections, sync, status and stop";
            Err(Fault::Refused(format!("there is no call `{other}`: the calls are {calls}")))
        }
    }
}

fn size(object: &serde_json::Map<String, Value>) -> Result<usize, Fault> {
    Ok(number(object, "size", wide(MOST_SIZE))?.map_or(DEFAULT_SIZE, far))
}

#[must_use]
pub(crate) fn encoded(call: &Call) -> Vec<u8> {
    let value = match call {
        Call::Search(searched) => json!({
            "query": searched.queries,
            "where": searched.filter,
            "collections": searched.collections,
            "size": searched.size,
            "compact": searched.compact,
            "fields": searched.fields,
            "deadline_ms": searched.deadline.map(|deadline| u64::try_from(deadline.as_millis()).unwrap_or(u64::MAX)),
        }),
        Call::Read(reading) => json!({
            "pointers": reading.pointers,
            "size": reading.size,
            "outline": reading.shape == View::Outline,
            "find": match &reading.shape { View::Find(text) => Some(text), View::Lines | View::Outline => None },
            "fields": reading.fields,
        }),
        Call::Sync(syncing) => json!({
            "collections": syncing.collections,
            "wait": match syncing.wait { Wait::Nothing => "nothing", Wait::Words => "words", Wait::Meaning => "meaning" },
            "patience_s": syncing.patience.as_secs(),
        }),
        Call::Collections | Call::Status | Call::Stop => json!({}),
    };
    value.to_string().into_bytes()
}
