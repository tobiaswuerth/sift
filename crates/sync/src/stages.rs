use std::fmt;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use sift_convert::{ConvertFault, FILE_CHANGED};
use sift_core::hash::{ContentHash, Hashing};
use sift_core::held::locked;
use sift_core::markup::titled;
use sift_core::num::wide;
use sift_core::text::decoded;
use sift_proto::converting::Sent;
use sift_sched::chain::{By, Emit, Spec, Step};
use sift_store::catalog::{Entry, Stamp, State};
use sift_store::failure::Failure;

use crate::addresses::Owner;
use crate::attempts::LongRead;
use crate::convert::{Format, drafted, format, native_content};
use crate::converting::{Lodging, TAKEN, convert, lodging, read_text, refuse};
use crate::encode;
use crate::folding::{MERGE, finish_fold};
use crate::gaps::{Cause, Gap};
use crate::noting::Noting;
use crate::records::record;
use crate::run::{Run, finish_work, note_fields, owner, resend, send, skip};
use crate::seal::{gather, index};
use crate::source::{Extract, Listed};
use crate::standing::{Sort, UNSETTLED, Unchanged, cut_off, fail_folder, fail_unread, spared, unchanged};
use crate::trials::{conversion, stands};
use crate::within::{RECORD, below, escaped};
use crate::work::{Converting, Fetch, FetchKind, Ready, Word, Work, held};

pub(crate) const MOST_FILE: u64 = 64 << 20;
const LEFT_BY_SYSTEMS: [&str; 4] = ["desktop.ini", "Thumbs.db", ".DS_Store", "autorun.inf"];
const HASH_STEP: u64 = 16 << 20;
const TOO_LARGE_TEXT: &str = "is larger than 64 MiB: split the file";
const RECORDS_READ: u64 = 1 << 20;
const UTF16_MARKS: [[u8; 2]; 2] = [[0xFF, 0xFE], [0xFE, 0xFF]];
const LONG_LINE: &str = "holds a line longer than 64 MiB: split it";
const LONG_UTF16: &str = "is larger than 64 MiB in UTF-16: save it as UTF-8";
const BROKEN_UTF16: &str = "begins as a text in UTF-16 and is none: save it as UTF-8";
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
        if !run.stopped() {
            step(&run, word, emit);
        }
        finish_work(&run, emit);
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
        Word::Text { fetch, content, bytes } => read_text(run, fetch, content, bytes, emit),
        Word::Turn(converting) => convert(run, *converting, emit),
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

const fn sort_of(target: &FetchKind) -> Sort {
    let many = is_records(target) || target.kind().is_some();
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

fn depth(folder: &str) -> usize {
    folder.bytes().filter(|byte| *byte == b'/').count().saturating_add(usize::from(!folder.is_empty()))
}

fn left_by_the_system(name: &str) -> bool {
    LEFT_BY_SYSTEMS.iter().any(|left| left.eq_ignore_ascii_case(name))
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
                fail_folder(run, folder, &failure);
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
            let own = listing.files.iter().any(|file| !left_by_the_system(&file.name));
            run.counts.met.fetch_add(u64::from(own), Ordering::Relaxed);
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
        let held = known
            .filter(|entry| entry.state.stamp() == Some(stamp) && !run.rederiving && !run.to_place.file(&entry.path));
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
    if let Some(reason) = refused {
        run.fail(entry.path, reason);
    }
}

fn fresh(run: &Run, target: &FetchKind, entry: &Entry) -> bool {
    let same = match (&entry.state, target.kind()) {
        (State::Failed { trial, .. }, _) => return stands(trial.as_ref(), target),
        (_, None) => return true,
        (State::Unfolded { converter, .. }, Some(kind)) => *converter == conversion(kind),
        (State::Held { content: None, .. }, Some(kind)) if kind.nests => return cut_off(run, target, &entry.path),
        (State::Held { .. } | State::Gone, Some(kind)) => !kind.nests,
    };
    let held = |content| crate::run::holds(run, content, target.kind());
    same && entry.state.content().is_none_or(held) && spared(run, target, &entry.path)
}

fn read_whole(run: &Run, mut fetch: Fetch, emit: &mut Emit<Work>) {
    let bytes = match read_extract(run, &mut fetch, MOST_FILE + 1) {
        Ok(bytes) => bytes,
        Err(failure) => return fail_unread(run, fetch.path, &failure.to_string()),
    };
    if wide(bytes.len()) > MOST_FILE {
        return read_large(run, fetch, &bytes, emit);
    }
    let content = fetch.target.content(ContentHash::of(&bytes));
    if fetch.target.nests() || run.claim(&content, fetch.target.kind()) {
        let weight = wide(bytes.len());
        send(run, emit, Word::Text { fetch, content, bytes }, weight);
    } else {
        run.note(held(fetch.path, fetch.stamp, content));
    }
}

fn read_extract(run: &Run, fetch: &mut Fetch, most: u64) -> Result<Vec<u8>, Failure> {
    let Extract { bytes, stamp } = run.source.read(&fetch.path, fetch.from, most)?;
    if stamp != fetch.stamp {
        fetch.stamp = UNSETTLED;
    }
    Ok(bytes)
}

fn read_large(run: &Run, fetch: Fetch, first: &[u8], emit: &mut Emit<Work>) {
    let Some(file) = fetch.target.kind().and_then(|_| run.source.local(&fetch.path)) else {
        return refuse(run, &fetch, &[ConvertFault::Refused(TOO_LARGE_TEXT.to_owned())]);
    };
    let content = match hashed(run, &fetch, first) {
        Ok(Some(bytes)) => fetch.target.content(bytes),
        Ok(None) => {
            let changed = Fetch { stamp: UNSETTLED, ..fetch };
            return refuse(run, &changed, &[ConvertFault::Changed(FILE_CHANGED.to_owned())]);
        }
        Err(failure) => return fail_unread(run, fetch.path, &failure.to_string()),
    };
    if fetch.target.nests() || run.claim(&content, fetch.target.kind()) {
        let sent = Sent::Path { path: file.to_string_lossy().into_owned(), size: fetch.stamp.size };
        let converting = Converting { fetch, content, sent, read: LongRead::default() };
        send(run, emit, Word::Turn(Box::new(converting)), 1);
    } else {
        run.note(held(fetch.path, fetch.stamp, content));
    }
}

fn hashed(run: &Run, fetch: &Fetch, first: &[u8]) -> Result<Option<ContentHash>, Failure> {
    let mut hashing = Hashing::default();
    hashing.add(first);
    let mut from = wide(first.len());
    loop {
        let Extract { bytes, stamp } = run.source.read(&fetch.path, from, HASH_STEP)?;
        if stamp != fetch.stamp {
            return Ok(None);
        }
        hashing.add(&bytes);
        from = from.saturating_add(wide(bytes.len()));
        if wide(bytes.len()) < HASH_STEP || from > fetch.stamp.size {
            return Ok((from == fetch.stamp.size).then(|| hashing.done()));
        }
    }
}

struct RecordSpan {
    bytes: Vec<u8>,
    last: bool,
}

enum Spanless {
    Unread(Failure),
    Unfit(&'static str),
}

impl fmt::Display for Spanless {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unread(failure) => failure.fmt(shown),
            Self::Unfit(reason) => shown.write_str(reason),
        }
    }
}

fn spanned(run: &Run, fetch: &mut Fetch) -> Result<RecordSpan, Spanless> {
    let mut span = RECORDS_READ;
    loop {
        let mut bytes = read_extract(run, fetch, span).map_err(Spanless::Unread)?;
        let last = wide(bytes.len()) < span;
        let paired = fetch.from == 0 && UTF16_MARKS.iter().any(|mark| bytes.starts_with(mark));
        if paired && last {
            let text = decoded(&bytes).ok_or(Spanless::Unfit(BROKEN_UTF16))?;
            return Ok(RecordSpan { bytes: text.into_bytes(), last });
        }
        let line = bytes.iter().rposition(|byte| *byte == b'\n').filter(|_| !paired);
        let cut = if last { Some(bytes.len()) } else { line.map(|place| place.saturating_add(1)) };
        if let Some(end) = cut {
            bytes.truncate(end);
            return Ok(RecordSpan { bytes, last });
        }
        if span >= MOST_FILE {
            return Err(Spanless::Unfit(if paired { LONG_UTF16 } else { LONG_LINE }));
        }
        span = span.saturating_mul(2);
    }
}

fn chunk(run: &Run, mut fetch: Fetch, emit: &mut Emit<Work>) {
    let RecordSpan { bytes, last } = match spanned(run, &mut fetch) {
        Ok(spanned) => spanned,
        Err(reason) => return fail_unread(run, fetch.path, &reason.to_string()),
    };
    let lines = wide(bytes.split(|byte| *byte == b'\n').count().saturating_sub(1));
    let Stamp { size, changed } = fetch.stamp;
    if last {
        let state = State::Held { size, changed, content: None };
        locked(&run.done).finals.push(Entry { path: fetch.path.clone(), state });
    } else {
        let next = Fetch {
            path: fetch.path.clone(),
            from: fetch.from.saturating_add(wide(bytes.len())),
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
    let content = native_content(Format::Records, ContentHash::of(line));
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
    if fresh {
        run.notes.note(content, Noting { fields: &record.fields, to_read: Vec::new(), placed: 0, kind: None });
    }
    let draft = fresh.then(|| drafted(content, titled(&record.title, &record.text), &record.fields, run.plan.policy));
    Some(Ready { entry, draft })
}

fn refuse_line(run: &Run, path: &str, gap: Gap) -> Option<Ready> {
    run.fail(path.to_owned(), gap.reason.clone());
    run.gaps.add(path, gap);
    None
}
