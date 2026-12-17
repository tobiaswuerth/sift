use std::time::Duration;

use serde_json::{Value, json};
use sift_core::num::{far, wide};
use sift_search::answer::MOST_SIZE;

use sift_search::read::Shape;

use crate::call::{Call, DEFAULT_SIZE, MOST_PATIENCE, Reading, Searched, Syncing, Wait};
use crate::json::{flag, keyed, number, texts, word};

const MOST_DEADLINE: u64 = 60_000;
const SEARCH: [&str; 5] = ["query", "where", "collections", "size", "deadline_ms"];
const READ: [&str; 4] = ["pointers", "size", "outline", "find"];
const SYNC: [&str; 3] = ["collections", "wait", "patience_s"];

pub(crate) fn decoded(name: &str, body: &[u8]) -> Result<Call, String> {
    let value: Value = if body.iter().all(u8::is_ascii_whitespace) {
        json!({})
    } else {
        serde_json::from_slice(body).map_err(|error| format!("the request is not JSON: {error}"))?
    };
    from(name, &value)
}

pub(crate) fn from(name: &str, value: &Value) -> Result<Call, String> {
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
                deadline,
            }))
        }
        "read" => {
            let object = keyed(value, &READ, &at)?;
            let shape = match (flag(object, "outline")?, word(object, "find")?) {
                (true, Some(_)) => return Err("give `outline` or `find`, not both".to_owned()),
                (true, None) => Shape::Outline,
                (false, Some(text)) => Shape::Find(text),
                (false, None) => Shape::Lines,
            };
            Ok(Call::Read(Reading { pointers: texts(object, "pointers")?, size: size(object)?, shape }))
        }
        "sync" => {
            let object = keyed(value, &SYNC, &at)?;
            let wait = match word(object, "wait")?.as_deref() {
                None | Some("words") => Wait::Words,
                Some("meaning") => Wait::Meaning,
                Some("nothing") => Wait::Nothing,
                Some(other) => return Err(format!("`wait` is `{other}`: give words, meaning or nothing")),
            };
            let patience = number(object, "patience_s", MOST_PATIENCE.as_secs())?
                .map_or(Duration::from_secs(50), Duration::from_secs);
            Ok(Call::Sync(Syncing { collections: texts(object, "collections")?, wait, patience }))
        }
        "collections" => keyed(value, &[], &at).map(|_| Call::Collections),
        "status" => keyed(value, &[], &at).map(|_| Call::Status),
        "stop" => keyed(value, &[], &at).map(|_| Call::Stop),
        other => {
            Err(format!("there is no call `{other}`: the calls are search, read, collections, sync, status and stop"))
        }
    }
}

fn size(object: &serde_json::Map<String, Value>) -> Result<usize, String> {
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
            "deadline_ms": searched.deadline.map(|deadline| u64::try_from(deadline.as_millis()).unwrap_or(u64::MAX)),
        }),
        Call::Read(reading) => json!({
            "pointers": reading.pointers,
            "size": reading.size,
            "outline": reading.shape == Shape::Outline,
            "find": match &reading.shape { Shape::Find(text) => Some(text), Shape::Lines | Shape::Outline => None },
        }),
        Call::Sync(syncing) => json!({
            "collections": syncing.collections,
            "wait": match syncing.wait { Wait::Nothing => "nothing", Wait::Words => "words", Wait::Meaning => "meaning" },
            "patience_s": syncing.patience.as_secs(),
        }),
        Call::Collections | Call::Status | Call::Stop => json!({}),
    };
    serde_json::to_vec(&value).unwrap_or_default()
}
