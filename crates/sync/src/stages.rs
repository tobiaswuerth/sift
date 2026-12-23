use std::sync::Arc;
use std::sync::atomic::Ordering;

use sift_convert::{ConvertFault, FILE_CHANGED};
use sift_core::hash::{ContentHash, Hashing};
use sift_core::held::locked;
use sift_core::markup::titled;
use sift_core::num::wide;
use sift_sched::chain::{By, Emit, Spec, Step};
use sift_store::catalog::{Entry, Stamp, State};
use sift_store::failure::Failure;

use crate::addresses::Owner;
use crate::convert::{Format, drafted, format};
use crate::converting::{Lodging, TAKEN, convert_file, convert_text, escaped, lodging};
use crate::encode;
use crate::folding::{MERGE, finish_fold};
use crate::gaps::{Cause, Gap};
use crate::records::record;
use crate::run::{RECORD, Run, done_work, note_fields, owner, resend, send, skip};
use crate::seal::{gather, index};
use crate::source::Listed;
use crate::standing::{Sort, Unchanged, fail_unread, unchanged};
use crate::trials::{stands, trial};
use crate::work::{Fetch, FetchKind, Ready, Word, Work, held};

const MOST_FILE: u64 = 64 << 20;
const HASH_STEP: u64 = 16 << 20;
const TOO_LARGE_TEXT: &str = "is larger than 64 MiB: split the file";
const RECORDS_READ: u64 = 1 << 20;
const MOST_NESTED: usize = 256;
const NOT_READ: &str = "is not a format sift reads: convert it to Markdown, text or JSON Lines";
pub(crate) const INDEX: usize = 4;

pub const WORD_STAGES: [&str; 6] = ["list", "diff", "read", "convert", "index", "merge"];

pub(crate) fn stages(run: &Arc<Run>) -> Vec<Spec<Work>> {
    let stage = |(place, (name, room)): (usize, (&'static str, u64))| {
        let by = if place == INDEX { By::PoolHolding } else { By::Pool };
        let run = Arc::clone(run);
        Spec { name, room, by: by(if place == MERGE { folds(run) } else { words(run) }) }
    };
    let mut specs: Vec<Spec<Work>> = WORD_STAGES.into_iter().zip(run.plan.rooms).enumerate().map(stage).collect();
    if let Some(pass) = &run.encoding {
        specs.extend(encode::specs(pass));
    }
    specs
}

fn words(run: Arc<Run>) -> Step<Work> {
    Box::new(move |work, emit| {
        let Work::Word(word) = work else { return };
        step(&run, word, emit);
        done_work(&run, emit);
    })
}

fn folds(run: Arc<Run>) -> Step<Work> {
    Box::new(move |work, emit| {
        let Work::Fold(fold) = work else { return };
        finish_fold(&run, &fold, emit);
    })
}

fn step(run: &Run, work: Word, emit: &mut Emit<Work>) {
    match work {
        Word::Folder(folder) => list(run, folder, emit),
        Word::Listed { folder, files } => compare(run, &folder, files, emit),
        Word::Read(fetch) if is_records(&fetch.target) => chunk(run, fetch, emit),
        Word::Read(fetch) => read_whole(run, fetch, emit),
        Word::Text { fetch, content, bytes } => convert_text(run, fetch, content, &bytes, emit),
        Word::File { fetch, content, file } => convert_file(run, fetch, content, &file, emit),
        Word::Records { path, line, bytes } => {
            let lines = (line..).zip(bytes.split(|byte| *byte == b'\n'));
            let file = RecordFile { path: &path, owner: owner(run, &path) };
            gather(run, lines.filter_map(|(number, text)| recorded(run, &file, number, text)).collect(), emit);
        }
        Word::Build(batch) => index(run, batch),
    }
}

const fn is_records(target: &FetchKind) -> bool {
    matches!(target, FetchKind::Native(Format::Records))
}

fn sort_of(target: &FetchKind) -> Sort {
    let many = is_records(target) || target.kind().is_some_and(|kind| kind.nests);
    if many { Sort::Record } else { Sort::File }
}

fn target_of(run: &Run, name: &str) -> Option<FetchKind> {
    if let Some(format) = format(name) {
        return Some(FetchKind::Native(format));
    }
    let converter = run.plan.converter.as_ref()?;
    let kind = converter.kind(name)?;
    Some(FetchKind::Converted { name: name.to_owned(), kind, converter: Arc::clone(converter) })
}

fn below(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") }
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
                fail_unread(run, folder, &failure.to_string());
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
                resend(run, emit, Word::Folder(sub), 1);
            }
        }
        if !listing.files.is_empty() {
            send(run, emit, Word::Listed { folder, files: listing.files }, 1);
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
        let known = match lodging(run, Owner::FILE, &path) {
            Lodging::Free(known) => known,
            Lodging::Twice => continue,
            Lodging::Taken => {
                run.fail(path, TAKEN.to_owned());
                continue;
            }
        };
        let held = known.filter(|entry| entry.state.stamp() == Some(stamp) && !run.rederiving);
        if let Some(entry) = held.filter(|entry| fresh(run, &target, entry)) {
            pass_over(run, sort_of(&target), entry);
        } else {
            send(run, emit, Word::Read(Fetch { path, stamp, target, from: 0, line: 1 }), 1);
        }
    }
}

fn pass_over(run: &Run, sort: Sort, entry: Entry) {
    let Unchanged { documents, refused } = unchanged(run, sort, &entry);
    run.counts.unchanged.fetch_add(documents, Ordering::Relaxed);
    run.keep_under(&format!("{}#", entry.path));
    if let Some(reason) = refused {
        run.fail(entry.path, reason);
    }
}

fn fresh(run: &Run, target: &FetchKind, entry: &Entry) -> bool {
    if let State::Failed { trial, .. } = &entry.state {
        return stands(trial.as_ref(), target);
    }
    let (Some(content), Some(kind)) = (entry.state.content(), target.kind()) else {
        return entry.state.content().is_none() || target.kind().is_none();
    };
    crate::run::holds(run, content, Some(kind))
}

fn read_whole(run: &Run, fetch: Fetch, emit: &mut Emit<Work>) {
    let bytes = match run.source.read(&fetch.path, 0, MOST_FILE + 1) {
        Ok(bytes) => bytes,
        Err(failure) => return fail_unread(run, fetch.path, &failure.to_string()),
    };
    if wide(bytes.len()) > MOST_FILE {
        return read_large(run, fetch, &bytes, emit);
    }
    let content = ContentHash::of(&bytes);
    let kind = fetch.target.kind().cloned();
    if kind.as_ref().is_some_and(|kind| kind.nests) || run.claim(&content, kind.as_ref()) {
        let weight = wide(bytes.len());
        send(run, emit, Word::Text { fetch, content, bytes }, weight);
    } else {
        run.note(held(fetch.path, fetch.stamp, content));
    }
}

fn read_large(run: &Run, fetch: Fetch, first: &[u8], emit: &mut Emit<Work>) {
    let Some(file) = fetch.target.kind().and_then(|_| run.source.local(&fetch.path)) else {
        return refuse(run, fetch, TOO_LARGE_TEXT);
    };
    let content = match hashed(run, &fetch, first) {
        Ok(Some(content)) => content,
        Ok(None) => return refuse(run, fetch, FILE_CHANGED),
        Err(failure) => return fail_unread(run, fetch.path, &failure.to_string()),
    };
    if fetch.target.kind().is_some_and(|kind| kind.nests) || run.claim(&content, fetch.target.kind()) {
        send(run, emit, Word::File { fetch, content, file }, 1);
    } else {
        run.note(held(fetch.path, fetch.stamp, content));
    }
}

fn refuse(run: &Run, fetch: Fetch, reason: &str) {
    let Stamp { size, changed } = fetch.stamp;
    let trial = trial(&fetch.target, &ConvertFault::Refused(reason.to_owned()));
    run.fail(fetch.path.clone(), reason.to_owned());
    run.note(Entry { path: fetch.path, state: State::Failed { size, changed, reason: reason.to_owned(), trial } });
}

fn hashed(run: &Run, fetch: &Fetch, first: &[u8]) -> Result<Option<ContentHash>, Failure> {
    let mut hashing = Hashing::default();
    hashing.add(first);
    let mut from = wide(first.len());
    while from <= fetch.stamp.size {
        let bytes = run.source.read(&fetch.path, from, HASH_STEP)?;
        hashing.add(&bytes);
        from = from.saturating_add(wide(bytes.len()));
        if wide(bytes.len()) < HASH_STEP {
            return Ok((from == fetch.stamp.size).then(|| hashing.done()));
        }
    }
    Ok(None)
}

fn chunk(run: &Run, fetch: Fetch, emit: &mut Emit<Work>) {
    let mut span = RECORDS_READ;
    let (mut bytes, end, last) = loop {
        let bytes = match run.source.read(&fetch.path, fetch.from, span) {
            Ok(bytes) => bytes,
            Err(failure) => {
                run.keep_under(&format!("{}#", fetch.path));
                return fail_unread(run, fetch.path, &failure.to_string());
            }
        };
        let last = wide(bytes.len()) < span;
        let cut = bytes.iter().rposition(|byte| *byte == b'\n').map(|place| place.saturating_add(1));
        match if last { Some(bytes.len()) } else { cut } {
            Some(end) => break (bytes, end, last),
            None if span >= MOST_FILE => {
                run.keep_under(&format!("{}#", fetch.path));
                return fail_unread(run, fetch.path, "holds a line longer than 64 MiB: split it");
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
        resend(run, emit, Word::Read(next), 1);
    }
    let weight = wide(bytes.len());
    send(run, emit, Word::Records { path: fetch.path, line: fetch.line, bytes }, weight);
}

struct RecordFile<'a> {
    path: &'a str,
    owner: Owner,
}

fn recorded(run: &Run, file: &RecordFile<'_>, number: u64, line: &[u8]) -> Option<Ready> {
    let path = file.path;
    if line.iter().all(u8::is_ascii_whitespace) {
        return None;
    }
    let record = match record(line, number) {
        Ok(record) => record,
        Err(unread) => {
            let reason = format!("line {number} {unread}");
            return refuse_line(run, path, Gap { place: number, reason, cause: Cause::Content });
        }
    };
    let content = ContentHash::of(line);
    let entry = held(format!("{path}#{}", escaped(&record.id)), RECORD, content);
    let known = match lodging(run, file.owner, &entry.path) {
        Lodging::Free(known) => known,
        Lodging::Twice => {
            let reason = format!(
                "line {number}: another record of this file has the id `{}` too: give each record its own id",
                record.id
            );
            return refuse_line(run, path, Gap { place: number, reason, cause: Cause::Content });
        }
        Lodging::Taken => {
            let reason = format!("line {number}: {TAKEN}");
            return refuse_line(run, path, Gap { place: number, reason, cause: Cause::Address });
        }
    };
    note_fields(run, path, number, record.dropped, record.first_dropped.as_deref());
    if !run.rederiving && known.is_some_and(|known| known.state.content() == Some(&content)) {
        run.counts.unchanged.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    let fresh = run.claim(&content, None);
    let draft = fresh.then(|| drafted(content, titled(&record.title, &record.text), &record.fields, run.plan.policy));
    Some(Ready { entry, draft })
}

fn refuse_line(run: &Run, path: &str, gap: Gap) -> Option<Ready> {
    run.fail(path.to_owned(), gap.reason.clone());
    run.gaps.add(path, gap);
    None
}
