use std::time::Duration;

use serde_json::{Map, Value};
use sift_engine::call::Call;
use sift_engine::fault::Fault;
use sift_engine::reply::{Described, Detail, Documents, Field, ModelStatus, Reply, Status, SyncPhase, Synced};
use sift_sched::chain::{StageReport, Tally};
use sift_search::answer::{Answer, Hit, Lines};
use sift_sync::WORD_STAGES;
use sift_sync::meaning::MEANING_STAGES;

use crate::http::Received;
use crate::json::replies::{ACTIVITIES, SAID_LOADING, SAID_READY_ON, SAID_UNLOADED, SAID_UNSET};

fn unfielded(value: Option<&Value>) -> Vec<(String, String)> {
    let mut fields = Vec::new();
    for (key, held) in value.and_then(Value::as_object).into_iter().flatten() {
        let values = held.as_array().map_or_else(|| vec![held], |values| values.iter().collect());
        fields.extend(values.into_iter().filter_map(Value::as_str).map(|value| (key.clone(), value.to_owned())));
    }
    fields
}

fn unpaired(value: Option<&Value>, key: &str) -> Vec<(String, String)> {
    let items = value.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object);
    items.map(|item| (text(item, key), text(item, "reason"))).collect()
}

fn object<'a>(value: &'a Value, at: &str) -> Result<&'a Map<String, Value>, Fault> {
    value.as_object().ok_or_else(|| Fault::Failed(format!("{at} is not an object")))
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

fn parsed(body: &[u8]) -> Result<Value, Fault> {
    serde_json::from_slice(body).map_err(|error| Fault::Failed(format!("the answer is not JSON: {error}")))
}

fn answer(value: &Value) -> Result<Answer, Fault> {
    let whole = object(value, "the answer")?;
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
            fields: unfielded(hit.get("fields")),
        });
    }
    let omitted = whole.get("omitted").and_then(Value::as_object);
    answer.left_out = list(omitted.and_then(|omitted| omitted.get("size")));
    answer.more = omitted.map_or(0, |omitted| count(omitted, "more"));
    let absent = whole.get("absent").and_then(Value::as_object).into_iter().flatten();
    answer.absent = absent.map(|(word, near)| (word.clone(), near.as_str().map(str::to_owned))).collect();
    Ok(answer)
}

fn documents(value: &Value) -> Result<Documents, Fault> {
    let whole = object(value, "the answer")?;
    let mut documents = Documents {
        left_out: list(whole.get("omitted")),
        failed: unpaired(whole.get("failed"), "pointer"),
        ..Documents::default()
    };
    for read in whole.get("documents").and_then(Value::as_array).into_iter().flatten() {
        let read = object(read, "a document")?;
        let rest = maybe(read, "rest");
        let fields = unfielded(read.get("fields"));
        documents.read.push(Lines { at: text(read, "at"), text: text(read, "text"), rest, fields });
    }
    Ok(documents)
}

fn listed<T>(value: &Value, key: &str, each: impl Fn(&Map<String, Value>) -> T) -> Result<Vec<T>, Fault> {
    let items = object(value, "the answer")?.get(key).and_then(Value::as_array).into_iter().flatten();
    items.map(|item| object(item, key).map(&each)).collect()
}

fn maybe(item: &Map<String, Value>, key: &str) -> Option<String> {
    item.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn described(item: &Map<String, Value>) -> Described {
    Described {
        name: text(item, "name"),
        source: text(item, "source"),
        documents: count(item, "documents"),
        passages: count(item, "passages"),
        encoded: count(item, "encoded"),
        fields: item
            .get("fields")
            .and_then(Value::as_array)
            .map_or_else(Vec::new, |fields| fields.iter().filter_map(Value::as_object).map(field).collect()),
        syncing: maybe(item, "syncing")
            .and_then(|said| ACTIVITIES.iter().find(|(_, known)| *known == said))
            .map(|(phase, _)| *phase),
        fault: maybe(item, "fault"),
    }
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

fn synced(item: &Map<String, Value>) -> Synced {
    let running = ACTIVITIES.iter().find(|(_, known)| *known == text(item, "state")).map(|(phase, _)| *phase);
    Synced {
        name: text(item, "name"),
        phase: running.filter(|phase| *phase != SyncPhase::Merging).unwrap_or(SyncPhase::Done),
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
    }
}

fn fault(received: &Received) -> Fault {
    let value = parsed(&received.body).unwrap_or(Value::Null);
    let said = value.get("error").and_then(Value::as_str);
    let reason = said.map_or_else(|| String::from_utf8_lossy(&received.body).into_owned(), str::to_owned);
    match received.status {
        400..=499 => Fault::Refused(reason),
        502..=504 => Fault::Unreachable(reason),
        _ => Fault::Failed(reason),
    }
}

fn model(whole: &Map<String, Value>, key: &str) -> ModelStatus {
    match text(whole, key).as_str() {
        SAID_UNSET | "" => ModelStatus::Unset,
        SAID_UNLOADED => ModelStatus::Unloaded,
        SAID_LOADING => ModelStatus::Loading,
        said => match said.strip_prefix(SAID_READY_ON) {
            Some(device) => ModelStatus::Ready { device: device.to_owned() },
            None => ModelStatus::Failed(said.to_owned()),
        },
    }
}

fn spans(stage: &Map<String, Value>, key: &str) -> Duration {
    Duration::from_secs_f64(stage.get(key).and_then(Value::as_f64).unwrap_or_default().max(0.0) / 1_000.0)
}

fn stage(stage: &Map<String, Value>) -> Option<StageReport> {
    let name = WORD_STAGES.iter().chain(&MEANING_STAGES).find(|known| **known == text(stage, "stage"))?;
    let tally = Tally {
        units: count(stage, "units"),
        work: spans(stage, "work_ms"),
        busy: spans(stage, "busy_ms"),
        ready: spans(stage, "ready_ms"),
        starved: spans(stage, "starved_ms"),
        blocked: spans(stage, "blocked_ms"),
    };
    Some(StageReport { name, tally })
}

fn detail(item: &Map<String, Value>) -> Detail {
    let stages = item.get("stages").and_then(Value::as_array).into_iter().flatten();
    Detail {
        described: described(item),
        manifest: count(item, "manifest"),
        segments: count(item, "segments"),
        dead: count(item, "dead_passages"),
        encoder: maybe(item, "encoder"),
        stages: stages.filter_map(Value::as_object).filter_map(stage).collect(),
        last: item.get("last_sync").and_then(Value::as_object).map(synced),
    }
}

fn status(value: &Value) -> Result<Status, Fault> {
    let whole = object(value, "the answer")?;
    Ok(Status {
        home: text(whole, "home"),
        model: model(whole, "model"),
        ranker: model(whole, "ranker"),
        door: maybe(whole, "door"),
        collections: listed(value, "collections", detail)?,
        remote: listed(value, "remote", described)?,
        broken: listed(value, "broken", described)?,
    })
}

pub(crate) fn settled(call: &Call, received: &Received) -> Result<Reply, Fault> {
    if received.status != 200 {
        return Err(fault(received));
    }
    let value = parsed(&received.body)?;
    Ok(match call {
        Call::Search(_) => Reply::Answer(answer(&value)?),
        Call::Read(_) => Reply::Documents(documents(&value)?),
        Call::Collections => Reply::Collections(listed(&value, "collections", described)?),
        Call::Sync(_) => Reply::Synced(listed(&value, "synced", synced)?),
        Call::Status => Reply::Status(Box::new(status(&value)?)),
        Call::Stop => Reply::Stopping,
    })
}
