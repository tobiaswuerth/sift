use serde_json::{Map, Value, json};
use sift_engine::reply::{Described, Detail, Documents, ModelStatus, Reply, Status, SyncPhase, Synced};
use sift_sched::chain::StageReport;
use sift_search::answer::Answer;

fn millis(span: std::time::Duration) -> f64 {
    (span.as_secs_f64() * 10_000.0).round() / 10.0
}

#[must_use]
pub(crate) fn encoded(reply: &Reply) -> Value {
    match reply {
        Reply::Answer(answer) => answered(answer),
        Reply::Documents(documents) => read(documents),
        Reply::Collections(listed) => json!({ "collections": listed.iter().map(described).collect::<Vec<_>>() }),
        Reply::Synced(synced) => json!({ "synced": synced.iter().map(sync).collect::<Vec<_>>() }),
        Reply::Status(status) => state(status),
        Reply::Stopping => json!({ "stopping": true }),
    }
}

fn read(documents: &Documents) -> Value {
    let shown = documents.read.iter().map(|lines| {
        let mut shown = Map::new();
        shown.insert("at".to_owned(), json!(lines.at));
        shown.insert("text".to_owned(), json!(lines.text));
        if let Some(rest) = &lines.rest {
            shown.insert("rest".to_owned(), json!(rest));
        }
        if !lines.fields.is_empty() {
            shown.insert("fields".to_owned(), fielded(&lines.fields));
        }
        Value::Object(shown)
    });
    let mut whole = Map::new();
    whole.insert("documents".to_owned(), Value::Array(shown.collect()));
    if !documents.left_out.is_empty() {
        whole.insert("omitted".to_owned(), json!(documents.left_out));
    }
    if !documents.failed.is_empty() {
        whole.insert("failed".to_owned(), json!(pairs(&documents.failed, "pointer")));
    }
    Value::Object(whole)
}

fn fielded(fields: &[(String, String)]) -> Value {
    let mut shown = Map::new();
    for (key, value) in fields {
        match shown.get_mut(key) {
            None => drop(shown.insert(key.clone(), json!(value))),
            Some(Value::Array(values)) => values.push(json!(value)),
            Some(held) => *held = json!([held.take(), value]),
        }
    }
    Value::Object(shown)
}

fn answered(answer: &Answer) -> Value {
    let several = answer.hits.iter().any(|hit| hit.phrasings != [0]);
    let hits: Vec<Value> = answer
        .hits
        .iter()
        .map(|hit| {
            let mut shown = Map::new();
            shown.insert("at".to_owned(), json!(hit.at));
            if !hit.under.is_empty() {
                shown.insert("under".to_owned(), json!(hit.under));
            }
            if several {
                shown.insert("for".to_owned(), json!(hit.phrasings));
            }
            if !hit.copies.is_empty() {
                shown.insert("copies".to_owned(), json!(hit.copies));
            }
            if !hit.fields.is_empty() {
                shown.insert("fields".to_owned(), fielded(&hit.fields));
            }
            if !hit.text.is_empty() {
                shown.insert("text".to_owned(), json!(hit.text));
            }
            Value::Object(shown)
        })
        .collect();
    let mut absent = Map::new();
    for (word, near) in &answer.absent {
        absent.insert(word.clone(), near.as_ref().map_or(Value::Null, |near| Value::String(near.clone())));
    }
    let mut shown = Map::new();
    if let Some(partial) = &answer.partial {
        shown.insert("partial".to_owned(), json!(partial));
    }
    if !absent.is_empty() {
        shown.insert("absent".to_owned(), Value::Object(absent));
    }
    shown.insert("hits".to_owned(), Value::Array(hits));
    let mut omitted = Map::new();
    if !answer.left_out.is_empty() {
        omitted.insert("size".to_owned(), json!(answer.left_out));
    }
    if answer.more > 0 {
        omitted.insert("more".to_owned(), json!(answer.more));
    }
    if !omitted.is_empty() {
        shown.insert("omitted".to_owned(), Value::Object(omitted));
    }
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
        ("syncing", json!(described.syncing.and_then(activity))),
        ("fault", json!(described.fault)),
    ];
    entries.into_iter().filter(|(_, value)| !value.is_null()).map(|(key, value)| (key.to_owned(), value)).collect()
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

fn sync(synced: &Synced) -> Value {
    let mut shown = Map::new();
    let counts = [
        ("added", synced.added),
        ("changed", synced.changed),
        ("removed", synced.removed),
        ("unchanged", synced.unchanged),
        ("skipped", synced.skipped),
        ("passages", synced.passages),
        ("encoded", synced.encoded),
    ];
    shown.insert("name".to_owned(), json!(synced.name));
    shown.insert("state".to_owned(), json!(state_of(synced)));
    for (key, count) in counts {
        shown.insert(key.to_owned(), json!(count));
    }
    if synced.failures > 0 {
        shown.insert("failed".to_owned(), json!(pairs(&synced.failed, "path")));
        shown.insert("failures".to_owned(), json!(synced.failures));
    }
    if let Some(fault) = &synced.fault {
        shown.insert("fault".to_owned(), json!(fault));
    }
    shown.insert("elapsed_ms".to_owned(), json!(synced.elapsed_ms));
    Value::Object(shown)
}

fn stages(stages: &[StageReport]) -> Vec<Value> {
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
        "model": loaded(&status.model),
        "ranker": loaded(&status.ranker),
        "door": status.door,
        "collections": status.collections.iter().map(detail).collect::<Vec<_>>(),
        "remote": status.remote.iter().map(described).collect::<Vec<_>>(),
        "broken": status.broken.iter().map(described).collect::<Vec<_>>(),
    })
}

pub(crate) const SAID_FAILED: &str = "failed";
pub(crate) const SAID_DONE: &str = "done";
pub(crate) const ACTIVITIES: [(SyncPhase, &str); 3] =
    [(SyncPhase::Words, "syncing words"), (SyncPhase::Meaning, "encoding"), (SyncPhase::Merging, "merging segments")];
pub(crate) const SAID_UNSET: &str = "none";
pub(crate) const SAID_UNLOADED: &str = "not loaded";
pub(crate) const SAID_LOADING: &str = "loading";
pub(crate) const SAID_READY_ON: &str = "ready on ";

fn activity(phase: SyncPhase) -> Option<&'static str> {
    ACTIVITIES.iter().find(|(known, _)| *known == phase).map(|(_, said)| *said)
}

fn state_of(synced: &Synced) -> &'static str {
    match synced.phase {
        _ if synced.fault.is_some() => SAID_FAILED,
        SyncPhase::Merging | SyncPhase::Done => SAID_DONE,
        running => activity(running).unwrap_or(SAID_DONE),
    }
}

fn loaded(status: &ModelStatus) -> String {
    match status {
        ModelStatus::Unset => SAID_UNSET.to_owned(),
        ModelStatus::Unloaded => SAID_UNLOADED.to_owned(),
        ModelStatus::Loading => SAID_LOADING.to_owned(),
        ModelStatus::Ready { device } => format!("{SAID_READY_ON}{device}"),
        ModelStatus::Failed(reason) => reason.clone(),
    }
}

#[must_use]
pub(crate) fn refused(reason: &str) -> Value {
    json!({ "error": reason })
}
