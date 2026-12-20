use std::sync::Arc;
use std::sync::atomic::Ordering;

use sift_convert::{ConvertFault, Converter, ConverterKind};
use sift_core::fields::front_matter;
use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::markup::{markdown, plain, titled};
use sift_core::num::wide;
use sift_core::text::{Converted, decoded};
use sift_index::segment::built;
use sift_proto::block::Piece;
use sift_sched::chain::{By, Emit, Spec};
use sift_store::catalog::{Entry, Stamp, State};
use sift_store::manifest::Conversion;

use crate::convert::{Format, drafted, drafted_as, format};
use crate::merge::{Fold, folded};
use crate::records::record;
use crate::run::{Ready, Run, Sealed, Sighting, Sort, note_fields, skip, unchanged_documents};
use crate::source::Listed;

const MOST_FILE: u64 = 64 << 20;
const RECORDS_READ: u64 = 4 << 20;
const MOST_NESTED: usize = 256;
const MOST_TRIES: usize = 2;
const RECORD: Stamp = Stamp { size: u64::MAX, changed: u64::MAX };
const TAKEN: &str = "its address is also another document's: rename the file or give the record another id";
const NOT_TEXT: &str = "is not text in UTF-8 or UTF-16: convert it to UTF-8";
const NOT_READ: &str = "is not a format sift reads: convert it to Markdown, text or JSON Lines";
pub(crate) const INDEX: usize = 4;
pub(crate) const MERGE: usize = 5;

#[derive(Clone)]
enum FetchKind {
    Native(Format),
    Converted { name: String, kind: ConverterKind, converter: Arc<dyn Converter> },
}

pub(crate) struct Fetch {
    path: String,
    stamp: Stamp,
    target: FetchKind,
    from: u64,
    line: u64,
}

pub(crate) enum Work {
    Folder(String),
    Listed { folder: String, files: Vec<Listed> },
    Read(Fetch),
    Text { fetch: Fetch, content: ContentHash, bytes: Vec<u8> },
    Records { path: String, line: u64, bytes: Vec<u8> },
    Build(Vec<Ready>),
    Fold(Fold),
}

pub const WORD_STAGES: [&str; 6] = ["list", "diff", "read", "convert", "index", "merge"];

pub(crate) fn stages(run: &Arc<Run>) -> Vec<Spec<Work>> {
    let stage = |(name, room): (&'static str, u64)| {
        let run = Arc::clone(run);
        Spec { name, room, by: By::Pool(Box::new(move |work: Work, emit: &mut Emit<Work>| step(&run, work, emit))) }
    };
    WORD_STAGES.into_iter().zip(run.plan.rooms).map(stage).collect()
}

fn step(run: &Run, work: Work, emit: &mut Emit<Work>) {
    match work {
        Work::Folder(folder) => list(run, folder, emit),
        Work::Listed { folder, files } => compare(run, &folder, files, emit),
        Work::Read(fetch) if is_records(&fetch.target) => chunk(run, fetch, emit),
        Work::Read(fetch) => read_whole(run, fetch, emit),
        Work::Text { fetch, content, bytes } => convert_text(run, fetch, content, &bytes, emit),
        Work::Records { path, line, bytes } => {
            let lines = (line..).zip(bytes.split(|byte| *byte == b'\n'));
            gather(run, lines.filter_map(|(number, text)| recorded(run, &path, number, text)).collect(), emit);
        }
        Work::Build(batch) => index(run, batch),
        Work::Fold(fold) => finish_fold(run, &fold),
    }
}

const fn is_records(target: &FetchKind) -> bool {
    matches!(target, FetchKind::Native(Format::Records))
}

const fn kind_of(target: &FetchKind) -> Option<&ConverterKind> {
    match target {
        FetchKind::Native(_) => None,
        FetchKind::Converted { kind, .. } => Some(kind),
    }
}

fn target_of(run: &Run, name: &str) -> Option<FetchKind> {
    if let Some(format) = format(name) {
        return Some(FetchKind::Native(format));
    }
    let converter = run.plan.converter.as_ref()?;
    let kind = converter.kind(name)?;
    Some(FetchKind::Converted { name: name.to_owned(), kind, converter: Arc::clone(converter) })
}

fn convert_text(run: &Run, fetch: Fetch, content: ContentHash, bytes: &[u8], emit: &mut Emit<Work>) {
    let (converted, fields, convert) = match &fetch.target {
        FetchKind::Native(format) => {
            let Some(text) = decoded(bytes) else {
                return fail_conversion(run, &fetch, NOT_TEXT.to_owned());
            };
            let fields = if matches!(format, Format::Markdown) { front_matter(&text) } else { Ok(Vec::new()) };
            let fields = match fields {
                Ok(fields) => fields,
                Err(fault) => {
                    skip(run, fetch.path.clone(), fault.to_string());
                    Vec::new()
                }
            };
            (native_text(*format, &text), fields, None)
        }
        FetchKind::Converted { name, kind, converter } => match convert_blocks(converter.as_ref(), name, bytes) {
            Ok(blocks) => (sift_convert::converted(&blocks), Vec::new(), Some(kind.clone())),
            Err(fault) => return fail_conversion(run, &fetch, fault.to_string()),
        },
    };
    let conversion = convert.map(|kind| Conversion { name: kind.name, version: kind.version });
    let draft = Some(drafted_as(content, converted, &fields, run.plan.policy, conversion));
    gather(run, vec![Ready { entry: held(fetch.path, fetch.stamp, content), draft }], emit);
}

fn native_text(format: Format, text: &str) -> Converted {
    if matches!(format, Format::Markdown) { markdown(text) } else { plain(text) }
}

fn convert_blocks(converter: &dyn Converter, name: &str, bytes: &[u8]) -> Result<Vec<Piece>, ConvertFault> {
    let mut last = ConvertFault::Ended(String::new());
    for _ in 1..=MOST_TRIES {
        match converter.convert(name, bytes.to_vec()) {
            Ok(blocks) => return Ok(blocks),
            Err(fault @ ConvertFault::Refused(_)) => return Err(fault),
            Err(fault) => last = fault,
        }
    }
    Err(last)
}

fn fail_conversion(run: &Run, fetch: &Fetch, reason: String) {
    let Stamp { size, changed } = fetch.stamp;
    run.fail(fetch.path.clone(), reason.clone());
    run.note(Entry { path: fetch.path.clone(), state: State::Failed { size, changed, reason } });
}

fn below(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") }
}

const fn held(path: String, stamp: Stamp, content: ContentHash) -> Entry {
    let Stamp { size, changed } = stamp;
    Entry { path, state: State::Held { size, changed, content: Some(content) } }
}

fn depth(folder: &str) -> usize {
    folder.bytes().filter(|byte| *byte == b'/').count().saturating_add(usize::from(!folder.is_empty()))
}

fn list(run: &Run, start: String, emit: &mut Emit<Work>) {
    let mut waiting = vec![start];
    while let Some(folder) = waiting.pop() {
        if depth(&folder) > MOST_NESTED {
            run.fail(folder, format!("is nested deeper than {MOST_NESTED} folders: flatten it"));
            continue;
        }
        if !locked(&run.folders).insert(ContentHash::of(folder.as_bytes()).short()) {
            continue;
        }
        let listing = match run.source.list(&folder) {
            Ok(listing) => listing,
            Err(failure) => {
                run.keep_under(&below(&folder, ""));
                run.fail(folder, failure.to_string());
                continue;
            }
        };
        for name in &listing.unnamed {
            run.fail(below(&folder, name), "has a name that is not Unicode: rename it".to_owned());
        }
        for sub in listing.folders.iter().map(|name| below(&folder, name)) {
            if emit.crowded() {
                waiting.push(sub);
            } else {
                emit.again(Work::Folder(sub), 1);
            }
        }
        if !listing.files.is_empty() {
            emit.on(Work::Listed { folder, files: listing.files }, 1);
        }
    }
}

fn compare(run: &Run, folder: &str, files: Vec<Listed>, emit: &mut Emit<Work>) {
    for file in files {
        let path = below(folder, &file.name);
        let stamp = Stamp { size: file.size, changed: file.changed };
        let Some(target) = target_of(run, &file.name) else {
            skip(run, path, NOT_READ.to_owned());
            continue;
        };
        let known = match run.see(&path, Sort::File) {
            Sighting::Found(entry) => Some(entry),
            Sighting::Missing => None,
            Sighting::Again => {
                if locked(&run.records).contains_key(&ContentHash::of(path.as_bytes()).short()) {
                    run.fail(path, TAKEN.to_owned());
                }
                continue;
            }
        };
        if known.as_ref().is_some_and(|entry| entry.state.stamp() == Some(RECORD)) {
            run.fail(path, TAKEN.to_owned());
            continue;
        }
        let held = known.as_ref().filter(|entry| entry.state.stamp() == Some(stamp));
        let fresh = held.is_some_and(|entry| fresh(run, &target, entry));
        if !run.rederiving && fresh {
            let role = if is_records(&target) { Sort::Record } else { Sort::File };
            let documents = held.map_or(0, |entry| unchanged_documents(run, &path, role, entry));
            run.counts.unchanged.fetch_add(documents, Ordering::Relaxed);
            run.keep_under(&format!("{path}#"));
        } else {
            emit.on(Work::Read(Fetch { path, stamp, target, from: 0, line: 1 }), 1);
        }
    }
}

fn fresh(run: &Run, target: &FetchKind, entry: &Entry) -> bool {
    let (Some(content), Some(kind)) = (entry.state.content(), kind_of(target)) else {
        return entry.state.content().is_none() || kind_of(target).is_none();
    };
    crate::run::holds(run, content, Some(kind))
}

fn read_whole(run: &Run, fetch: Fetch, emit: &mut Emit<Work>) {
    let bytes = match run.source.read(&fetch.path, 0, MOST_FILE + 1) {
        Ok(bytes) => bytes,
        Err(failure) => return run.fail(fetch.path, failure.to_string()),
    };
    if wide(bytes.len()) > MOST_FILE {
        let reason = "is larger than 64 MiB: split the file".to_owned();
        run.fail(fetch.path.clone(), reason.clone());
        let Stamp { size, changed } = fetch.stamp;
        return run.note(Entry { path: fetch.path, state: State::Failed { size, changed, reason } });
    }
    let content = ContentHash::of(&bytes);
    let kind = kind_of(&fetch.target).cloned();
    if run.claim(&content, kind.as_ref()) {
        let weight = wide(bytes.len());
        emit.on(Work::Text { fetch, content, bytes }, weight);
    } else {
        run.note(held(fetch.path, fetch.stamp, content));
    }
}

fn chunk(run: &Run, fetch: Fetch, emit: &mut Emit<Work>) {
    let mut span = RECORDS_READ;
    let (mut bytes, end, last) = loop {
        let bytes = match run.source.read(&fetch.path, fetch.from, span) {
            Ok(bytes) => bytes,
            Err(failure) => {
                run.keep_under(&format!("{}#", fetch.path));
                return run.fail(fetch.path, failure.to_string());
            }
        };
        let last = wide(bytes.len()) < span;
        let cut = bytes.iter().rposition(|byte| *byte == b'\n').map(|place| place.saturating_add(1));
        match if last { Some(bytes.len()) } else { cut } {
            Some(end) => break (bytes, end, last),
            None if span >= MOST_FILE => {
                run.keep_under(&format!("{}#", fetch.path));
                return run.fail(fetch.path, "holds a line longer than 64 MiB: split it".to_owned());
            }
            None => span = span.saturating_mul(2),
        }
    };
    bytes.truncate(end);
    let lines = wide(bytes.split(|byte| *byte == b'\n').count().saturating_sub(1));
    let Stamp { size, changed } = fetch.stamp;
    if last {
        let state = State::Held { size, changed, content: None };
        locked(&run.done).finals.push(Entry { path: fetch.path.clone(), state });
    } else {
        let next = Fetch {
            path: fetch.path.clone(),
            from: fetch.from.saturating_add(wide(end)),
            line: fetch.line.saturating_add(lines),
            target: fetch.target.clone(),
            stamp: fetch.stamp,
        };
        emit.again(Work::Read(next), 1);
    }
    let weight = wide(bytes.len());
    emit.on(Work::Records { path: fetch.path, line: fetch.line, bytes }, weight);
}

fn escaped(id: &str) -> String {
    id.replace('%', "%25").replace(':', "%3A").replace('#', "%23")
}

fn recorded(run: &Run, path: &str, number: u64, line: &[u8]) -> Option<Ready> {
    if line.iter().all(u8::is_ascii_whitespace) {
        return None;
    }
    let record = match record(line, number) {
        Ok(record) => record,
        Err(unread) => {
            run.fail(path.to_owned(), format!("line {number} {unread}"));
            return None;
        }
    };
    let content = ContentHash::of(line);
    let entry = held(format!("{path}#{}", escaped(&record.id)), RECORD, content);
    let hash = ContentHash::of(entry.path.as_bytes()).short();
    let known = match run.see(&entry.path, Sort::Record) {
        Sighting::Found(entry) => Some(entry),
        Sighting::Missing => None,
        Sighting::Again => {
            let held = locked(&run.records);
            let reason = match held.get(&hash) {
                Some(source) if source == path => format!(
                    "line {number}: another record of this file has the id `{}` too: give each record its own id",
                    record.id
                ),
                Some(_) | None => format!("line {number}: {TAKEN}"),
            };
            drop(held);
            run.fail(path.to_owned(), reason);
            return None;
        }
    };
    if known.as_ref().is_some_and(|known| known.state.stamp() != Some(RECORD)) {
        run.fail(path.to_owned(), format!("line {number}: {TAKEN}"));
        return None;
    }
    locked(&run.records).insert(hash, path.to_owned());
    note_fields(run, path, number, record.dropped, record.first_dropped.as_deref());
    if !run.rederiving && known.is_some_and(|known| known.state.content() == Some(&content)) {
        run.counts.unchanged.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    let fresh = run.claim(&content, None);
    let draft = fresh.then(|| drafted(content, titled(&record.title, &record.text), &record.fields, run.plan.policy));
    Some(Ready { entry, draft })
}

fn gather(run: &Run, ready: Vec<Ready>, emit: &mut Emit<Work>) {
    let mut pending = locked(&run.pending);
    for item in ready {
        match &item.draft {
            Some(draft) => {
                pending.rows = pending.rows.saturating_add(draft.cuts.len());
                pending.bytes = pending.bytes.saturating_add(wide(draft.converted.text().len()));
                pending.ready.push(item);
            }
            None => run.note(item.entry),
        }
    }
    if pending.rows >= run.plan.segment_rows {
        let batch = std::mem::take(&mut *pending);
        emit.on(Work::Build(batch.ready), batch.bytes);
    }
}

fn index(run: &Run, batch: Vec<Ready>) {
    let mut entries = Vec::new();
    let mut drafts = Vec::new();
    for ready in batch {
        entries.push(ready.entry);
        drafts.extend(ready.draft);
    }
    let contents = drafts.iter().map(|draft| draft.hash).collect();
    let id = run.collection.fresh();
    match built(&run.collection, id, drafts) {
        Ok(segment) => {
            run.counts.passages.fetch_add(u64::from(segment.rows), Ordering::Relaxed);
            let mut done = locked(&run.done);
            done.sealed.push(Sealed { segment, contents });
            done.entries.extend(entries);
        }
        Err(failure) => run.stop(failure),
    }
}

fn finish_fold(run: &Run, fold: &Fold) {
    let fixed = |id: u64| locked(&run.fixed).contains(&id);
    match folded(&run.collection, fold, &fixed) {
        Ok(true) => {}
        Ok(false) => locked(&run.fixed).extend(fold.segments()),
        Err(failure) => run.stop(failure),
    }
    locked(&run.folding).retain(|held| held != fold);
}
