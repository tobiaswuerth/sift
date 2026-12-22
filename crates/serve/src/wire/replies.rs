use std::time::Duration;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sift_engine::call::Call;
use sift_engine::fault::Fault;
use sift_engine::reply::{Described, Detail, Documents, Field, Missed, ModelStatus, Reply, Status, SyncPhase, Synced};
use sift_sched::chain::{StageReport, Tally};
use sift_search::answer::{Answer, Hit, Lines, Missing};
use sift_sync::WORD_STAGES;
use sift_sync::encode::MEANING_STAGES;
use sift_sync::report::{Dropped, Loss, Skipped};

use crate::wire::bodies::{
    AnswerBody, CollectionBody, CollectionsBody, DetailBody, DocumentsBody, DroppedBody, ErrorBody, FieldBody, HitBody,
    LinesBody, LostBody, OmittedBody, SkippedBody, StageBody, StatusBody, StoppingBody, SyncReportBody, SyncedBody,
    UnreadBody, fielded, unfielded,
};
use crate::wire::phases::{phase, said};

pub(crate) const SAID_FAILED: &str = "failed";
pub(crate) const SAID_DONE: &str = "done";
const SAID_UNSET: &str = "none";
const SAID_UNLOADED: &str = "not loaded";
const SAID_LOADING: &str = "loading";
const SAID_READY_ON: &str = "ready on ";
const MILLIS_PER_SECOND: f64 = 1_000.0;
const TENTHS_OF_MILLIS_PER_SECOND: f64 = 10_000.0;

fn answered(answer: &Answer) -> AnswerBody {
    let several = answer.hits.iter().any(|hit| hit.phrasings != [0]);
    let hit = |hit: &Hit| HitBody {
        at: hit.at.clone(),
        under: hit.under.clone(),
        phrasings: if several { hit.phrasings.clone() } else { Vec::new() },
        copies: hit.copies.clone(),
        fields: fielded(&hit.fields),
        marked: hit.marked,
        cut: hit.cut,
        text: hit.text.clone(),
    };
    let absent =
        answer.absent.iter().map(|each| (each.word.clone(), each.nearest.clone().map_or(Value::Null, Value::String)));
    let omitted = OmittedBody { size: answer.left_out.clone(), more: answer.more };
    let listed = !omitted.size.is_empty() || omitted.more > 0;
    AnswerBody {
        partial: answer.partial.clone(),
        absent: absent.collect(),
        hits: answer.hits.iter().map(hit).collect(),
        omitted: listed.then_some(omitted),
    }
}

fn answer(body: AnswerBody) -> Answer {
    let hit = |hit: HitBody| Hit {
        fields: unfielded(&hit.fields),
        phrasings: if hit.phrasings.is_empty() { vec![0] } else { hit.phrasings },
        at: hit.at,
        under: hit.under,
        text: hit.text,
        copies: hit.copies,
        marked: hit.marked,
        cut: hit.cut,
    };
    let missing = |(word, near): (String, Value)| Missing { word, nearest: near.as_str().map(str::to_owned) };
    let omitted = body.omitted.unwrap_or_default();
    Answer {
        absent: body.absent.into_iter().map(missing).collect(),
        hits: body.hits.into_iter().map(hit).collect(),
        left_out: omitted.size,
        more: omitted.more,
        partial: body.partial,
        ..Answer::default()
    }
}

fn read(documents: &Documents) -> DocumentsBody {
    let lines = |lines: &Lines| LinesBody {
        at: lines.at.clone(),
        text: lines.text.clone(),
        rest: lines.rest.clone(),
        fields: fielded(&lines.fields),
    };
    let unread =
        documents.failed.iter().map(|each| UnreadBody { pointer: each.pointer.clone(), reason: each.reason.clone() });
    DocumentsBody {
        documents: documents.read.iter().map(lines).collect(),
        omitted: documents.left_out.clone(),
        failed: unread.collect(),
    }
}

fn documents(body: DocumentsBody) -> Documents {
    let lines =
        |lines: LinesBody| Lines { fields: unfielded(&lines.fields), at: lines.at, text: lines.text, rest: lines.rest };
    Documents {
        read: body.documents.into_iter().map(lines).collect(),
        left_out: body.omitted,
        failed: body.failed.into_iter().map(|each| Missed { pointer: each.pointer, reason: each.reason }).collect(),
    }
}

fn described(described: &Described) -> CollectionBody {
    let field = |field: &Field| FieldBody {
        name: field.name.clone(),
        kind: field.kind.clone(),
        common: field.common.clone(),
        values: field.values,
    };
    CollectionBody {
        name: described.name.clone(),
        source: described.source.clone(),
        documents: described.documents,
        passages: described.passages,
        encoded: described.encoded,
        fields: described.fields.iter().map(field).collect(),
        syncing: described.syncing.and_then(said).map(str::to_owned),
        fault: described.fault.clone(),
    }
}

fn collection(body: CollectionBody) -> Described {
    let field =
        |field: FieldBody| Field { name: field.name, kind: field.kind, common: field.common, values: field.values };
    Described {
        name: body.name,
        source: body.source,
        documents: body.documents,
        passages: body.passages,
        encoded: body.encoded,
        fields: body.fields.into_iter().map(field).collect(),
        syncing: body.syncing.as_deref().and_then(phase),
        fault: body.fault,
    }
}

fn state_of(synced: &Synced) -> &'static str {
    if synced.fault.is_some() {
        return SAID_FAILED;
    }
    if matches!(synced.phase, SyncPhase::Merging | SyncPhase::Done) {
        return SAID_DONE;
    }
    said(synced.phase).unwrap_or(SAID_DONE)
}

fn skipped_bodies(list: &[Skipped]) -> Vec<SkippedBody> {
    list.iter().map(|each| SkippedBody { path: each.path.clone(), reason: each.reason.clone() }).collect()
}

fn skipped_entries(list: Vec<SkippedBody>) -> Vec<Skipped> {
    list.into_iter().map(|each| Skipped { path: each.path, reason: each.reason }).collect()
}

fn reported(synced: &Synced) -> SyncReportBody {
    let lost = synced.lost.iter().map(|each| LostBody { path: each.path.clone(), reason: each.reason.clone() });
    let dropped =
        synced.dropped_fields.iter().map(|each| DroppedBody { path: each.path.clone(), field: each.field.clone() });
    SyncReportBody {
        name: synced.name.clone(),
        state: state_of(synced).to_owned(),
        added: synced.added,
        changed: synced.changed,
        removed: synced.removed,
        unchanged: synced.unchanged,
        skipped: synced.skipped,
        skipped_files: if synced.skipped > 0 { skipped_bodies(&synced.skipped_files) } else { Vec::new() },
        passages: synced.passages,
        encoded: synced.encoded,
        failed: if synced.failures > 0 { skipped_bodies(&synced.failed) } else { Vec::new() },
        failures: synced.failures,
        lost: if synced.losses > 0 { lost.collect() } else { Vec::new() },
        losses: synced.losses,
        dropped: synced.dropped,
        dropped_fields: dropped.collect(),
        fault: synced.fault.clone(),
        elapsed_ms: synced.elapsed_ms,
    }
}

fn synced(body: SyncReportBody) -> Synced {
    let running = phase(&body.state).filter(|phase| *phase != SyncPhase::Merging);
    Synced {
        name: body.name,
        phase: running.unwrap_or(SyncPhase::Done),
        added: body.added,
        changed: body.changed,
        removed: body.removed,
        unchanged: body.unchanged,
        skipped: body.skipped,
        skipped_files: skipped_entries(body.skipped_files),
        passages: body.passages,
        encoded: body.encoded,
        failed: skipped_entries(body.failed),
        failures: body.failures,
        lost: body.lost.into_iter().map(|each| Loss { path: each.path, reason: each.reason }).collect(),
        losses: body.losses,
        dropped: body.dropped,
        dropped_fields: body
            .dropped_fields
            .into_iter()
            .map(|each| Dropped { path: each.path, field: each.field })
            .collect(),
        fault: body.fault,
        elapsed_ms: body.elapsed_ms,
    }
}

fn millis(span: Duration) -> f64 {
    (span.as_secs_f64() * TENTHS_OF_MILLIS_PER_SECOND).round() / 10.0
}

fn spans(millis: f64) -> Duration {
    Duration::try_from_secs_f64(millis.max(0.0) / MILLIS_PER_SECOND).unwrap_or(Duration::MAX)
}

fn staged(stage: &StageReport) -> StageBody {
    StageBody {
        stage: stage.name.to_owned(),
        units: stage.tally.units,
        work_ms: millis(stage.tally.work),
        busy_ms: millis(stage.tally.busy),
        ready_ms: millis(stage.tally.ready),
        starved_ms: millis(stage.tally.starved),
        blocked_ms: millis(stage.tally.blocked),
    }
}

fn stage(body: &StageBody) -> Option<StageReport> {
    let name = WORD_STAGES.iter().chain(&MEANING_STAGES).find(|known| **known == body.stage)?;
    let tally = Tally {
        units: body.units,
        work: spans(body.work_ms),
        busy: spans(body.busy_ms),
        ready: spans(body.ready_ms),
        starved: spans(body.starved_ms),
        blocked: spans(body.blocked_ms),
    };
    Some(StageReport { name, tally })
}

fn detailed(detail: &Detail) -> DetailBody {
    DetailBody {
        described: described(&detail.described),
        manifest: detail.manifest,
        segments: detail.segments,
        dead_passages: detail.dead,
        encoder: detail.encoder.clone(),
        stages: detail.stages.iter().map(staged).collect(),
        last_sync: detail.last.as_ref().map(reported),
    }
}

fn detail(body: DetailBody) -> Detail {
    Detail {
        stages: body.stages.iter().filter_map(stage).collect(),
        described: collection(body.described),
        manifest: body.manifest,
        segments: body.segments,
        dead: body.dead_passages,
        encoder: body.encoder,
        last: body.last_sync.map(synced),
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

fn model(said: &str) -> ModelStatus {
    match said {
        SAID_UNSET | "" => ModelStatus::Unset,
        SAID_UNLOADED => ModelStatus::Unloaded,
        SAID_LOADING => ModelStatus::Loading,
        said => said.strip_prefix(SAID_READY_ON).map_or_else(
            || ModelStatus::Failed(said.to_owned()),
            |device| ModelStatus::Ready { device: device.to_owned() },
        ),
    }
}

fn stated(status: &Status) -> StatusBody {
    StatusBody {
        home: status.home.clone(),
        model: loaded(&status.model),
        ranker: loaded(&status.ranker),
        door: status.door.clone(),
        config: status.config.clone(),
        tokens: status.tokens.clone(),
        collections: status.collections.iter().map(detailed).collect(),
        remote: status.remote.iter().map(described).collect(),
        broken: status.broken.iter().map(described).collect(),
        held: status.held.iter().map(described).collect(),
    }
}

fn status(body: StatusBody) -> Status {
    Status {
        model: model(&body.model),
        ranker: model(&body.ranker),
        home: body.home,
        door: body.door,
        config: body.config,
        tokens: body.tokens,
        collections: body.collections.into_iter().map(detail).collect(),
        remote: body.remote.into_iter().map(collection).collect(),
        broken: body.broken.into_iter().map(collection).collect(),
        held: body.held.into_iter().map(collection).collect(),
    }
}

fn bodied(reply: &Reply) -> Value {
    match reply {
        Reply::Answer(answer) => json!(answered(answer)),
        Reply::Documents(documents) => json!(read(documents)),
        Reply::Collections(listed) => json!(CollectionsBody { collections: listed.iter().map(described).collect() }),
        Reply::Synced(listed) => json!(SyncedBody { synced: listed.iter().map(reported).collect() }),
        Reply::Status(status) => json!(stated(status)),
        Reply::Stopping => json!(StoppingBody { stopping: true }),
    }
}

pub(crate) fn encoded(reply: &Reply) -> Vec<u8> {
    bodied(reply).to_string().into_bytes()
}

pub(crate) fn text(reply: &Reply) -> String {
    bodied(reply).to_string()
}

pub(crate) fn pretty(reply: &Reply) -> String {
    format!("{:#}", bodied(reply))
}

pub(crate) fn refused(reason: &str) -> Vec<u8> {
    serde_json::json!({ "error": reason }).to_string().into_bytes()
}

fn parsed<T: DeserializeOwned>(body: &[u8]) -> Result<T, Fault> {
    serde_json::from_slice(body).map_err(|error| Fault::Failed(format!("the answer is not the JSON expected: {error}")))
}

fn fault(code: u16, body: &[u8]) -> Fault {
    let reason = if let Ok(said) = parsed::<ErrorBody>(body) {
        if said.error.is_empty() { wordless(code) } else { said.error }
    } else {
        worded(code, body)
    };
    match code {
        400..=499 => Fault::Refused(reason),
        502..=504 => Fault::Unreachable(reason),
        _ => Fault::Failed(reason),
    }
}

fn worded(code: u16, body: &[u8]) -> String {
    let raw = String::from_utf8_lossy(body);
    if raw.trim().is_empty() { wordless(code) } else { raw.into_owned() }
}

fn wordless(code: u16) -> String {
    format!("the remote engine answered status {code} with no reason")
}

pub(crate) fn settled(call: &Call, code: u16, body: &[u8]) -> Result<Reply, Fault> {
    if code != 200 {
        return Err(fault(code, body));
    }
    Ok(match call {
        Call::Search(_) => Reply::Answer(answer(parsed(body)?)),
        Call::Read(_) => Reply::Documents(documents(parsed(body)?)),
        Call::Collections => {
            Reply::Collections(parsed::<CollectionsBody>(body)?.collections.into_iter().map(collection).collect())
        }
        Call::Sync(_) => Reply::Synced(parsed::<SyncedBody>(body)?.synced.into_iter().map(synced).collect()),
        Call::Status => Reply::Status(Box::new(status(parsed(body)?))),
        Call::Stop => Reply::Stopping,
    })
}
