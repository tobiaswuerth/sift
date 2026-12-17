use serde_json::{Map, Value, json};
use sift_sched::chain::Report as Stage;
use sift_search::answer::{Answer, Hit, Lines};

use crate::reply::{Described, Detail, Documents, Field, Reply, Status, Synced};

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
        Reply::Stopping => json!({ "stopping": true }),
    }
}

fn answered(answer: &Answer) -> Value {
    let several = answer.hits.iter().any(|hit| hit.phrasings != [0]);
    let hits: Vec<Value> = answer
        .hits
        .iter()
        .map(|hit| {
            let mut shown = Map::new();
            shown.insert("at".to_owned(), json!(hit.at));
            shown.insert("under".to_owned(), json!(hit.under));
            if several {
                shown.insert("for".to_owned(), json!(hit.phrasings));
            }
            if !hit.copies.is_empty() {
                shown.insert("copies".to_owned(), json!(hit.copies));
            }
            shown.insert("text".to_owned(), json!(hit.text));
            Value::Object(shown)
        })
        .collect();
    let mut absent = Map::new();
    for (word, near) in &answer.absent {
        absent.insert(word.clone(), near.as_ref().map_or(Value::Null, |near| Value::String(near.clone())));
    }
    let mut shown = Map::new();
    shown.insert("partial".to_owned(), json!(answer.partial));
    if !absent.is_empty() {
        shown.insert("absent".to_owned(), Value::Object(absent));
    }
    shown.insert("hits".to_owned(), Value::Array(hits));
    shown.insert("omitted".to_owned(), json!({ "size": answer.left_out, "more": answer.more }));
    Value::Object(shown)
}

fn described(described: &Described) -> Value {
    Value::Object(described_object(described))
}

fn described_object(described: &Described) -> Map<String, Value> {
    let fields = described
        .fields
        .iter()
        .map(|field| json!({ "name": field.name, "kind": field.kind, "common": field.common, "values": field.values }));
    let entries = [
        ("name", json!(described.name)),
        ("source", json!(described.source)),
        ("documents", json!(described.documents)),
        ("passages", json!(described.passages)),
        ("encoded", json!(described.encoded)),
        ("fields", fields.collect()),
        ("syncing", json!(described.syncing)),
        ("fault", json!(described.fault)),
    ];
    entries.into_iter().map(|(key, value)| (key.to_owned(), value)).collect()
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
        "failures": synced.failures,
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
    let mut shown = described_object(&detail.described);
    shown.insert("manifest".to_owned(), json!(detail.manifest));
    shown.insert("segments".to_owned(), json!(detail.segments));
    shown.insert("dead_passages".to_owned(), json!(detail.dead));
    shown.insert("encoder".to_owned(), json!(detail.encoder));
    shown.insert("stages".to_owned(), json!(stages(&detail.stages)));
    shown.insert("last_sync".to_owned(), detail.last.as_ref().map_or(Value::Null, sync));
    Value::Object(shown)
}

fn state(status: &Status) -> Value {
    json!({
        "home": status.home,
        "model": status.model,
        "door": status.door,
        "collections": status.collections.iter().map(detail).collect::<Vec<_>>(),
        "remote": status.remote.iter().map(described).collect::<Vec<_>>(),
        "broken": status.broken.iter().map(described).collect::<Vec<_>>(),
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
    let absent = whole.get("absent").and_then(Value::as_object).into_iter().flatten();
    answer.absent = absent.map(|(word, near)| (word.clone(), near.as_str().map(str::to_owned))).collect();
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
        let rest = maybe(read, "rest");
        documents.read.push(Lines { at: text(read, "at"), text: text(read, "text"), rest });
    }
    Ok(documents)
}

fn listed<T>(body: &[u8], key: &str, each: impl Fn(&Map<String, Value>) -> T) -> Result<Vec<T>, String> {
    let value = parsed(body)?;
    let items = object(&value, "the answer")?.get(key).and_then(Value::as_array).into_iter().flatten();
    items.map(|item| object(item, key).map(&each)).collect()
}

fn maybe(item: &Map<String, Value>, key: &str) -> Option<String> {
    item.get(key).and_then(Value::as_str).map(str::to_owned)
}

pub(crate) fn collections(body: &[u8]) -> Result<Vec<Described>, String> {
    listed(body, "collections", |item| Described {
        name: text(item, "name"),
        source: text(item, "source"),
        documents: count(item, "documents"),
        passages: count(item, "passages"),
        encoded: count(item, "encoded"),
        fields: item
            .get("fields")
            .and_then(Value::as_array)
            .map_or_else(Vec::new, |fields| fields.iter().filter_map(Value::as_object).map(field).collect()),
        syncing: maybe(item, "syncing"),
        fault: maybe(item, "fault"),
    })
}

fn field(item: &Map<String, Value>) -> Field {
    let common = item.get("common").and_then(Value::as_array);
    let common = common.map(|values| values.iter().filter_map(Value::as_str).map(str::to_owned).collect());
    Field {
        name: text(item, "name"),
        kind: text(item, "kind"),
        common: common.unwrap_or_default(),
        values: count(item, "values"),
    }
}

pub(crate) fn synced(body: &[u8]) -> Result<Vec<Synced>, String> {
    listed(body, "synced", |item| Synced {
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
        failures: count(item, "failures"),
        fault: maybe(item, "fault"),
        elapsed_ms: count(item, "elapsed_ms"),
    })
}

pub(crate) fn fault(body: &[u8]) -> String {
    let value = parsed(body).unwrap_or(Value::Null);
    value.get("error").and_then(Value::as_str).map_or_else(|| String::from_utf8_lossy(body).into_owned(), str::to_owned)
}

#[must_use]
pub(crate) fn refused(reason: &str) -> Value {
    json!({ "error": reason })
}
