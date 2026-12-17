use serde_json::{Map, Value, json};
use sift_sched::chain::Report as Stage;
use sift_search::answer::{Answer, Hit, Lines};

use crate::reply::{Described, Detail, Documents, Reply, Status, Synced};

fn millis(span: std::time::Duration) -> f64 {
    (span.as_secs_f64() * 10_000.0).round() / 10.0
}

#[must_use]
pub(crate) fn encoded(reply: &Reply) -> Value {
    match reply {
        Reply::Answer(answer) => answered(answer),
        Reply::Documents(documents) => json!({
            "documents": documents.read.iter().map(|lines| json!({ "at": lines.at, "text": lines.text, "rest": lines.rest })).collect::<Vec<_>>(),
            "omitted": documents.left_out,
            "failed": pairs(&documents.failed, "pointer"),
        }),
        Reply::Collections(listed) => json!({ "collections": listed.iter().map(described).collect::<Vec<_>>() }),
        Reply::Synced(synced) => json!({ "synced": synced.iter().map(sync).collect::<Vec<_>>() }),
        Reply::Status(status) => state(status),
    }
}

fn answered(answer: &Answer) -> Value {
    let several = answer.hits.iter().any(|hit| hit.phrasings != [0]);
    let hits: Vec<Value> = answer
        .hits
        .iter()
        .map(|hit| {
            let mut shown = json!({ "at": hit.at, "under": hit.under, "text": hit.text });
            if let Some(object) = shown.as_object_mut() {
                if several {
                    object.insert("for".to_owned(), json!(hit.phrasings));
                }
                if !hit.copies.is_empty() {
                    object.insert("copies".to_owned(), json!(hit.copies));
                }
            }
            shown
        })
        .collect();
    json!({
        "partial": answer.partial,
        "hits": hits,
        "omitted": { "size": answer.left_out, "more": answer.more },
    })
}

fn described(described: &Described) -> Value {
    json!({
        "name": described.name,
        "source": described.source,
        "documents": described.documents,
        "passages": described.passages,
        "encoded": described.encoded,
        "syncing": described.syncing,
    })
}

fn pairs(pairs: &[(String, String)], key: &str) -> Vec<Value> {
    let mut shown = Vec::new();
    for (named, reason) in pairs {
        let mut pair = Map::new();
        pair.insert(key.to_owned(), json!(named));
        pair.insert("reason".to_owned(), json!(reason));
        shown.push(Value::Object(pair));
    }
    shown
}

fn unpaired(value: Option<&Value>, key: &str) -> Vec<(String, String)> {
    let items = value.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object);
    items.map(|item| (text(item, key), text(item, "reason"))).collect()
}

fn sync(synced: &Synced) -> Value {
    let failed = pairs(&synced.failed, "path");
    json!({
        "name": synced.name,
        "state": synced.state,
        "added": synced.added,
        "changed": synced.changed,
        "removed": synced.removed,
        "unchanged": synced.unchanged,
        "skipped": synced.skipped,
        "passages": synced.passages,
        "encoded": synced.encoded,
        "failed": failed,
        "fault": synced.fault,
        "elapsed_ms": synced.elapsed_ms,
    })
}

fn stages(stages: &[Stage]) -> Vec<Value> {
    let shown = stages.iter().map(|stage| {
        json!({
            "stage": stage.name,
            "units": stage.tally.units,
            "work_ms": millis(stage.tally.work),
            "busy_ms": millis(stage.tally.busy),
            "ready_ms": millis(stage.tally.ready),
            "starved_ms": millis(stage.tally.starved),
            "blocked_ms": millis(stage.tally.blocked),
        })
    });
    shown.collect()
}

fn detail(detail: &Detail) -> Value {
    let mut shown = described(&detail.described);
    if let Some(object) = shown.as_object_mut() {
        object.insert("manifest".to_owned(), json!(detail.manifest));
        object.insert("segments".to_owned(), json!(detail.segments));
        object.insert("dead_passages".to_owned(), json!(detail.dead));
        object.insert("encoder".to_owned(), json!(detail.encoder));
        object.insert("stages".to_owned(), json!(stages(&detail.stages)));
    }
    shown
}

fn state(status: &Status) -> Value {
    json!({
        "home": status.home,
        "model": status.model,
        "door": status.door,
        "collections": status.collections.iter().map(detail).collect::<Vec<_>>(),
        "remote": status.remote.iter().map(described).collect::<Vec<_>>(),
    })
}

fn object<'a>(value: &'a Value, at: &str) -> Result<&'a Map<String, Value>, String> {
    value.as_object().ok_or_else(|| format!("{at} is not an object"))
}

fn text(object: &Map<String, Value>, key: &str) -> String {
    object.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

fn count(object: &Map<String, Value>, key: &str) -> u64 {
    object.get(key).and_then(Value::as_u64).unwrap_or_default()
}

fn list(value: Option<&Value>) -> Vec<String> {
    let items = value.and_then(Value::as_array).into_iter().flatten();
    items.filter_map(|item| item.as_str().map(str::to_owned)).collect()
}

fn parsed(body: &[u8]) -> Result<Value, String> {
    serde_json::from_slice(body).map_err(|error| format!("the answer is not JSON: {error}"))
}

pub(crate) fn answer(body: &[u8]) -> Result<Answer, String> {
    let value = parsed(body)?;
    let whole = object(&value, "the answer")?;
    let mut answer =
        Answer { partial: whole.get("partial").and_then(Value::as_str).map(str::to_owned), ..Answer::default() };
    for hit in whole.get("hits").and_then(Value::as_array).into_iter().flatten() {
        let hit = object(hit, "a hit")?;
        let phrasings = hit.get("for").and_then(Value::as_array).into_iter().flatten();
        let phrasings: Vec<u32> = phrasings.filter_map(|number| u32::try_from(number.as_u64()?).ok()).collect();
        answer.hits.push(Hit {
            at: text(hit, "at"),
            under: text(hit, "under"),
            text: text(hit, "text"),
            copies: list(hit.get("copies")),
            phrasings: if phrasings.is_empty() { vec![0] } else { phrasings },
        });
    }
    let omitted = whole.get("omitted").and_then(Value::as_object);
    answer.left_out = list(omitted.and_then(|omitted| omitted.get("size")));
    answer.more = omitted.map_or(0, |omitted| count(omitted, "more"));
    Ok(answer)
}

pub(crate) fn documents(body: &[u8]) -> Result<Documents, String> {
    let value = parsed(body)?;
    let whole = object(&value, "the answer")?;
    let mut documents = Documents {
        left_out: list(whole.get("omitted")),
        failed: unpaired(whole.get("failed"), "pointer"),
        ..Documents::default()
    };
    for read in whole.get("documents").and_then(Value::as_array).into_iter().flatten() {
        let read = object(read, "a document")?;
        let rest = read.get("rest").and_then(Value::as_str).map(str::to_owned);
        documents.read.push(Lines { at: text(read, "at"), text: text(read, "text"), rest });
    }
    Ok(documents)
}

pub(crate) fn collections(body: &[u8]) -> Result<Vec<Described>, String> {
    let value = parsed(body)?;
    let listed = object(&value, "the answer")?.get("collections").and_then(Value::as_array).into_iter().flatten();
    listed
        .map(|item| {
            let item = object(item, "a collection")?;
            Ok(Described {
                name: text(item, "name"),
                source: text(item, "source"),
                documents: count(item, "documents"),
                passages: count(item, "passages"),
                encoded: count(item, "encoded"),
                syncing: item.get("syncing").and_then(Value::as_str).map(str::to_owned),
            })
        })
        .collect()
}

pub(crate) fn synced(body: &[u8]) -> Result<Vec<Synced>, String> {
    let value = parsed(body)?;
    let listed = object(&value, "the answer")?.get("synced").and_then(Value::as_array).into_iter().flatten();
    listed
        .map(|item| {
            let item = object(item, "a sync")?;
            Ok(Synced {
                name: text(item, "name"),
                state: text(item, "state"),
                added: count(item, "added"),
                changed: count(item, "changed"),
                removed: count(item, "removed"),
                unchanged: count(item, "unchanged"),
                skipped: count(item, "skipped"),
                passages: count(item, "passages"),
                encoded: count(item, "encoded"),
                failed: unpaired(item.get("failed"), "path"),
                fault: item.get("fault").and_then(Value::as_str).map(str::to_owned),
                elapsed_ms: count(item, "elapsed_ms"),
            })
        })
        .collect()
}

pub(crate) fn fault(body: &[u8]) -> String {
    let value = parsed(body).unwrap_or(Value::Null);
    value.get("error").and_then(Value::as_str).map_or_else(|| String::from_utf8_lossy(body).into_owned(), str::to_owned)
}

#[must_use]
pub(crate) fn refused(reason: &str) -> Value {
    json!({ "error": reason })
}
