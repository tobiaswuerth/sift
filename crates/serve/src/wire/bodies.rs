use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sift_core::fields::FieldValue;

use crate::wire::paging::{PagesBody, PagesToldBody};
use crate::wire::settings::SettingsBody;
use crate::wire::skips::{SkippedBody, empty};

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct HitBody {
    pub(crate) at: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) under: String,
    #[serde(rename = "for", skip_serializing_if = "Vec::is_empty")]
    pub(crate) phrasings: Vec<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) copies: Vec<String>,
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub(crate) fields: Map<String, Value>,
    #[serde(rename = "mark", skip_serializing_if = "empty")]
    pub(crate) marked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) newer: Option<String>,
    #[serde(rename = "cut", skip_serializing_if = "empty")]
    pub(crate) cut: bool,
    #[serde(rename = "match", skip_serializing_if = "Option::is_none")]
    pub(crate) focus: Option<usize>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) text: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct OmittedBody {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) size: Vec<String>,
    #[serde(skip_serializing_if = "empty")]
    pub(crate) more: u64,
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub(crate) struct AnswerBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) partial: Option<String>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub(crate) absent: Map<String, Value>,
    pub(crate) hits: Vec<HitBody>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) omitted: Option<OmittedBody>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub(crate) took_ms: Map<String, Value>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct LinesBody {
    pub(crate) at: String,
    pub(crate) text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) rest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) note: Option<String>,
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub(crate) fields: Map<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) newer: Option<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct UnreadBody {
    pub(crate) pointer: String,
    pub(crate) reason: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub(crate) struct DocumentsBody {
    pub(crate) documents: Vec<LinesBody>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) omitted: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) failed: Vec<UnreadBody>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct FieldBody {
    pub(crate) name: String,
    pub(crate) kind: String,
    pub(crate) common: Vec<String>,
    pub(crate) values: u64,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct CollectionBody {
    pub(crate) name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) source: String,
    pub(crate) documents: u64,
    pub(crate) passages: u64,
    pub(crate) encoded: u64,
    #[serde(skip_serializing_if = "empty")]
    pub(crate) numberless: u64,
    pub(crate) fields: Vec<FieldBody>,
    #[serde(skip_serializing_if = "empty")]
    pub(crate) more_fields: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) syncing: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) fault: Option<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub(crate) struct CollectionsBody {
    pub(crate) collections: Vec<CollectionBody>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct LostBody {
    pub(crate) path: String,
    pub(crate) reason: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct DroppedBody {
    pub(crate) path: String,
    pub(crate) field: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct SyncReportBody {
    pub(crate) name: String,
    pub(crate) state: String,
    pub(crate) added: u64,
    pub(crate) changed: u64,
    pub(crate) removed: u64,
    pub(crate) unchanged: u64,
    pub(crate) skipped: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) skipped_files: Vec<SkippedBody>,
    pub(crate) passages: u64,
    pub(crate) encoded: u64,
    #[serde(skip_serializing_if = "empty")]
    pub(crate) restarts: u64,
    #[serde(skip_serializing_if = "empty")]
    pub(crate) retaken: u64,
    #[serde(skip_serializing_if = "empty")]
    pub(crate) numberless: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) numberless_files: Vec<SkippedBody>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) failed: Vec<SkippedBody>,
    #[serde(skip_serializing_if = "empty")]
    pub(crate) failures: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) lost: Vec<LostBody>,
    #[serde(skip_serializing_if = "empty")]
    pub(crate) losses: u64,
    #[serde(skip_serializing_if = "empty")]
    pub(crate) dropped: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) dropped_fields: Vec<DroppedBody>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) long_files: Vec<LongFileBody>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) fault: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) pages: Option<PagesToldBody>,
    pub(crate) elapsed_ms: u64,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct LongFileBody {
    pub(crate) path: String,
    pub(crate) turns: u64,
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub(crate) struct SyncedBody {
    pub(crate) synced: Vec<SyncReportBody>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct StageBody {
    pub(crate) stage: String,
    pub(crate) units: u64,
    pub(crate) work_ms: f64,
    pub(crate) busy_ms: f64,
    pub(crate) ready_ms: f64,
    pub(crate) starved_ms: f64,
    pub(crate) blocked_ms: f64,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct TextlessDocumentBody {
    pub(crate) path: String,
    pub(crate) pages: u64,
    pub(crate) without_text: u64,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct UnreadDocumentBody {
    pub(crate) path: String,
    pub(crate) pages: u64,
    pub(crate) unread: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) cause: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct PageCountBody<D> {
    pub(crate) documents: u64,
    pub(crate) pages: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) listed: Vec<D>,
    pub(crate) counted_whole: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) fault: Option<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct DetailBody {
    #[serde(flatten)]
    pub(crate) described: CollectionBody,
    pub(crate) manifest: u64,
    pub(crate) segments: u64,
    pub(crate) dead_passages: u64,
    pub(crate) encoder: Option<String>,
    pub(crate) stages: Vec<StageBody>,
    pub(crate) last_sync: Option<SyncReportBody>,
    pub(crate) pages_without_text: PageCountBody<TextlessDocumentBody>,
    pub(crate) pages_unread: PageCountBody<UnreadDocumentBody>,
    pub(crate) pages: PagesBody,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) numberless_files: Vec<SkippedBody>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) numberless_fault: Option<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub(crate) struct StatusBody {
    pub(crate) home: String,
    #[serde(default)]
    pub(crate) settings: SettingsBody,
    #[serde(default)]
    pub(crate) model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) model_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) model_unanswered: Option<String>,
    #[serde(default)]
    pub(crate) ranker: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) ranker_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) ranker_unanswered: Option<String>,
    #[serde(default)]
    pub(crate) reader: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) reader_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) reader_unanswered: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) agents: Vec<AgentBody>,
    #[serde(default)]
    pub(crate) door: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) certificate: Option<CertificateBody>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) config: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) tokens: Option<String>,
    #[serde(default)]
    pub(crate) collections: Vec<DetailBody>,
    #[serde(default)]
    pub(crate) remote: Vec<CollectionBody>,
    #[serde(default)]
    pub(crate) broken: Vec<CollectionBody>,
    #[serde(default)]
    pub(crate) held: Vec<CollectionBody>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct HostedBody {
    pub(crate) model: String,
    pub(crate) state: String,
    pub(crate) rows: u32,
    pub(crate) bytes: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) why: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct DeviceBody {
    pub(crate) device: String,
    pub(crate) name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) memory_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) free_bytes: Option<u64>,
    pub(crate) models: Vec<HostedBody>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct AgentBody {
    pub(crate) agent: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) fault: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) refused: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) put_off: bool,
    pub(crate) devices: Vec<DeviceBody>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) unplaced: Vec<HostedBody>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct CertificateBody {
    pub(crate) file: String,
    pub(crate) begins: Option<String>,
    pub(crate) ends: Option<String>,
    pub(crate) state: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct LoadedBody {
    pub(crate) model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) model_note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) model_unanswered: Option<String>,
    pub(crate) ranker: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) ranker_note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) ranker_unanswered: Option<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct StoppingBody {
    pub(crate) stopping: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) note: Option<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct ErrorBody {
    pub(crate) error: String,
}

fn single(value: Value) -> Value {
    let Value::Array(mut values) = value else { return value };
    match values.as_mut_slice() {
        [only] => only.take(),
        _ => Value::Array(values),
    }
}

pub(crate) fn fielded(fields: &[FieldValue]) -> Map<String, Value> {
    let mut grouped: Map<String, Value> = Map::new();
    for field in fields {
        let held = grouped.entry(field.name.clone()).or_insert_with(|| Value::Array(Vec::new()));
        held.as_array_mut().into_iter().for_each(|values| values.push(Value::String(field.value.clone())));
    }
    grouped.into_iter().map(|(name, value)| (name, single(value))).collect()
}

pub(crate) fn unfielded(shown: &Map<String, Value>) -> Vec<FieldValue> {
    let mut fields = Vec::new();
    for (key, held) in shown {
        let values = held.as_array().map_or_else(|| vec![held], |values| values.iter().collect());
        let named = |value: &str| FieldValue { name: key.clone(), value: value.to_owned() };
        fields.extend(values.into_iter().filter_map(Value::as_str).map(named));
    }
    fields
}
