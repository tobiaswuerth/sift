use serde::de::DeserializeOwned;
use std::time::Duration;

use serde_json::{Map, Value, json};
use sift_engine::call::Call;
use sift_engine::certificate::WARNED_DAYS;
use sift_engine::fault::Fault;
use sift_engine::reply::{
    CertificateState, CertificateStatus, Described, Detail, Documents, Field, Missed, ModelStatus, Models, PageCount,
    Reply, Status, TextlessDocument, UnreadDocument, WithoutVector,
};
use sift_search::answer::{Answer, Hit, Lines, Missing, STEPS, Timed};

use crate::wire::bodies::{
    AnswerBody, CertificateBody, CollectionBody, CollectionsBody, DetailBody, DocumentsBody, ErrorBody, FieldBody,
    HitBody, LinesBody, LoadedBody, OmittedBody, PageCountBody, StatusBody, StoppingBody, SyncedBody,
    TextlessDocumentBody, UnreadBody, UnreadDocumentBody, fielded, unfielded,
};
use crate::wire::paging::{pages, pages_body};
use crate::wire::phases::{phase, said};
use crate::wire::reports::{reported, skipped_bodies, skipped_entries, stage, staged, synced, tenths};

const MOST_REASON: usize = 1_000;
const MOST_PAGE: usize = 200;
const MOST_STEP_MS: f64 = 86_400_000.0;
const SAID_UNSET: &str = "none";
const SAID_UNLOADED: &str = "not loaded";
const SAID_LOADING: &str = "loading";
const SAID_READY_ON: &str = "ready on ";
const SAID_SOUND: &str = "sound";
const SAID_EARLY: &str = "is not valid yet, so callers refuse the door until it begins: check the clock of this \
                          machine, or put a certificate that is valid now and its key in the place of these files";
const RENEWED: &str = "put a new certificate and its key in the place of these files, and the door shows it without a \
                       restart";
const SAID_ENDED: &str = "has ended, so callers refuse the door: put a new certificate and its key in the place of \
                          these files, and the door shows it without a restart";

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
    let took = answer.steps.iter().map(|timed| (timed.step.to_owned(), json!(tenths(timed.took))));
    AnswerBody {
        partial: answer.partial.clone(),
        absent: absent.collect(),
        hits: answer.hits.iter().map(hit).collect(),
        omitted: listed.then_some(omitted),
        took_ms: took.collect(),
    }
}

fn timed(took: &Map<String, Value>) -> Vec<Timed> {
    let sound = |told: &f64| told.is_finite() && *told >= 0.0;
    let told = |step: &str| took.get(step).and_then(Value::as_f64).filter(sound);
    let lasting = |ms: f64| Duration::from_secs_f64(ms.min(MOST_STEP_MS) / 1_000.0);
    STEPS.iter().filter_map(|step| Some(Timed { step, took: lasting(told(step)?) })).collect()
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
        steps: timed(&body.took_ms),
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
        numberless: described.numberless,
        fields: described.fields.iter().map(field).collect(),
        more_fields: described.more_fields,
        note: described.note.clone(),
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
        numberless: body.numberless,
        fields: body.fields.into_iter().map(field).collect(),
        more_fields: body.more_fields,
        note: body.note,
        syncing: body.syncing.as_deref().and_then(phase),
        fault: body.fault,
    }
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
        pages_without_text: page_count_body(&detail.textless, textless_body),
        pages_unread: page_count_body(&detail.unread, unread_body),
        pages: pages_body(&detail.pages),
        numberless_files: skipped_bodies(&detail.without_vector.named),
        numberless_fault: detail.without_vector.fault.clone(),
    }
}

fn page_count_body<D, B>(count: &PageCount<D>, body: impl Fn(&D) -> B) -> PageCountBody<B> {
    PageCountBody {
        documents: count.documents,
        pages: count.pages,
        listed: count.named.iter().map(body).collect(),
        counted_whole: count.whole,
        fault: count.fault.clone(),
    }
}

fn page_count<D, B>(body: PageCountBody<B>, document: impl Fn(B) -> D) -> PageCount<D> {
    PageCount {
        documents: body.documents,
        pages: body.pages,
        named: body.listed.into_iter().map(document).collect(),
        whole: body.counted_whole,
        fault: body.fault,
    }
}

fn textless_body(document: &TextlessDocument) -> TextlessDocumentBody {
    TextlessDocumentBody { path: document.path.clone(), pages: document.pages, without_text: document.without }
}

fn textless(body: TextlessDocumentBody) -> TextlessDocument {
    TextlessDocument { path: body.path, pages: body.pages, without: body.without_text }
}

fn unread_body(document: &UnreadDocument) -> UnreadDocumentBody {
    let UnreadDocument { path, pages, unread, cause } = document.clone();
    UnreadDocumentBody { path, pages, unread, cause }
}

fn unread(body: UnreadDocumentBody) -> UnreadDocument {
    UnreadDocument { path: body.path, pages: body.pages, unread: body.unread, cause: body.cause }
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
        textless: page_count(body.pages_without_text, textless),
        unread: page_count(body.pages_unread, unread),
        pages: pages(body.pages),
        without_vector: WithoutVector { named: skipped_entries(body.numberless_files), fault: body.numberless_fault },
    }
}

fn loaded(status: &ModelStatus) -> String {
    match status {
        ModelStatus::Unset => SAID_UNSET.to_owned(),
        ModelStatus::Unloaded => SAID_UNLOADED.to_owned(),
        ModelStatus::Loading => SAID_LOADING.to_owned(),
        ModelStatus::Ready { device, .. } => format!("{SAID_READY_ON}{device}"),
        ModelStatus::Failed(reason) => reason.clone(),
    }
}

fn model(said: &str, note: Option<String>) -> ModelStatus {
    match said {
        SAID_UNSET | "" => ModelStatus::Unset,
        SAID_UNLOADED => ModelStatus::Unloaded,
        SAID_LOADING => ModelStatus::Loading,
        said => said.strip_prefix(SAID_READY_ON).map_or_else(
            || ModelStatus::Failed(said.to_owned()),
            |device| ModelStatus::Ready { device: device.to_owned(), note },
        ),
    }
}

fn said_ending() -> String {
    format!("ends within {WARNED_DAYS} days: {RENEWED}")
}

fn vouching(certificate: &CertificateStatus) -> CertificateBody {
    let state = match &certificate.state {
        CertificateState::Sound => SAID_SOUND.to_owned(),
        CertificateState::Early => SAID_EARLY.to_owned(),
        CertificateState::Ending => said_ending(),
        CertificateState::Ended => SAID_ENDED.to_owned(),
        CertificateState::Unfit(reason) => reason.clone(),
    };
    let CertificateStatus { file, begins, ends, .. } = certificate.clone();
    CertificateBody { file, begins, ends, state }
}

fn vouched(body: CertificateBody) -> CertificateStatus {
    let state = match body.state.as_str() {
        SAID_SOUND => CertificateState::Sound,
        SAID_EARLY => CertificateState::Early,
        SAID_ENDED => CertificateState::Ended,
        said if said == said_ending() => CertificateState::Ending,
        reason => CertificateState::Unfit(reason.to_owned()),
    };
    CertificateStatus { file: body.file, begins: body.begins, ends: body.ends, state }
}

fn stated(status: &Status) -> StatusBody {
    StatusBody {
        home: status.home.clone(),
        model: loaded(&status.model),
        model_note: status.model.note().map(str::to_owned),
        ranker: loaded(&status.ranker),
        ranker_note: status.ranker.note().map(str::to_owned),
        reader: loaded(&status.reader),
        reader_note: status.reader.note().map(str::to_owned),
        door: status.door.clone(),
        certificate: status.certificate.as_ref().map(vouching),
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
        model: model(&body.model, body.model_note),
        ranker: model(&body.ranker, body.ranker_note),
        reader: model(&body.reader, body.reader_note),
        home: body.home,
        door: body.door,
        certificate: body.certificate.map(vouched),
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
        Reply::Loaded(Models { model, ranker }) => json!(LoadedBody {
            model: loaded(model),
            model_note: model.note().map(str::to_owned),
            ranker: loaded(ranker),
            ranker_note: ranker.note().map(str::to_owned),
        }),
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

fn brief(text: &str, most: usize) -> String {
    let Some((end, _)) = text.char_indices().nth(most) else { return text.to_owned() };
    format!("{}…", text.get(..end).unwrap_or_default())
}

fn worded(code: u16, body: &[u8]) -> String {
    let raw = String::from_utf8_lossy(body);
    if matches!(raw.trim(), "" | "{}") { wordless(code) } else { brief(&raw, MOST_PAGE) }
}

fn fault(code: u16, body: &[u8]) -> Fault {
    let said = parsed::<ErrorBody>(body).map_or_default(|said| said.error);
    let explained = !said.is_empty();
    let reason = if explained { brief(&said, MOST_REASON) } else { worded(code, body) };
    match code {
        400 if explained => Fault::Misasked(reason),
        400..=499 => Fault::Refused(reason),
        502..=504 => Fault::Unreachable(reason),
        _ => Fault::Failed(reason),
    }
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
        Call::Load(_) => {
            let body = parsed::<LoadedBody>(body)?;
            Reply::Loaded(Models {
                model: model(&body.model, body.model_note),
                ranker: model(&body.ranker, body.ranker_note),
            })
        }
        Call::Status => Reply::Status(Box::new(status(parsed(body)?))),
        Call::Stop => Reply::Stopping,
    })
}
