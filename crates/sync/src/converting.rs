use std::sync::atomic::Ordering;

use sift_convert::{ConvertFault, ConverterKind, FILE_CHANGED, TurnEnd, woven};
use sift_core::fields::{FieldValue, HeldFields};
use sift_core::front_matter::{self, FrontMatter};
use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::wide;
use sift_core::page::PageToRead;
use sift_core::text::{Converted, decoded};
use sift_core::wire::Writer;
use sift_index::segment::Derived;
use sift_proto::block::Piece;
use sift_proto::converting::Sent;
use sift_proto::page::write_to_read;
use sift_proto::readout::{Body, Readout, write_content};
use sift_sched::chain::Emit;
use sift_store::catalog::{Entry, Stamp, State};

use crate::addresses::Owner;
use crate::attempts::{LongRead, turned};
use crate::claims::Mishap;
use crate::convert::{Format, drafted_as, format, native_content, native_text};
use crate::gaps::{Cause, Gap};
use crate::noting::Noting;
use crate::placing::{ReadTexts, read_texts};
use crate::run::{Run, checked, drawing, located, note_fields, note_turns, owner, resend, skip};
use crate::seal::gather;
use crate::source::Source;
use crate::standing::{Settled, failed, settled, unsettled, vanished};
use crate::trials::{conversion, trial};
use crate::within::{RECORD, escaped, of_record};
use crate::work::{Converting, Fetch, FetchKind, Ready, Word, Work, asked, held, weight_of};

pub(crate) const TAKEN: &str = "its address is also another document's: rename the file or give the record another id";
const NOT_TEXT: &str = "is not text in UTF-8 or UTF-16: convert it to UTF-8";
const INSIDE_TWICE: &str = "is held twice under one name by its file: only the first is read";
const PAGES_LEFT_OUT: &str = "of the pages a model read, as their text would pass 32 MiB: split the file";
const INSIDE_UNREAD: &str = "is not a format sift reads inside another file: unpack it";

struct Unfolded {
    read: LongRead,
    ready: Vec<Ready>,
    fault: Option<ConvertFault>,
}

struct Laid {
    converted: Converted,
    fields: HeldFields,
    to_read: Vec<PageToRead>,
    placed: u64,
}

struct Told {
    content: ContentHash,
    fields: Vec<FieldValue>,
    to_read: Vec<PageToRead>,
}

pub(crate) enum Lodging {
    Free(Option<Entry>),
    Twice,
    Taken,
}

pub(crate) fn lodging(run: &Run, owner: Owner, address: &str) -> Lodging {
    let known = located(run, address);
    if known.as_ref().is_some_and(|known| of_record(&known.entry) == (owner == Owner::FILE)) {
        return Lodging::Taken;
    }
    let hash = ContentHash::of(address.as_bytes()).short();
    if address.contains('#')
        && let Some(holder) = run.addresses.take(hash, owner)
    {
        return if holder == owner { Lodging::Twice } else { Lodging::Taken };
    }
    match known {
        Some(known) if !run.mark(&known) => Lodging::Twice,
        known => Lodging::Free(known.map(|known| known.entry)),
    }
}

pub(crate) fn read_text(run: &Run, fetch: Fetch, content: ContentHash, bytes: Vec<u8>, emit: &mut Emit<Work>) {
    match &fetch.target {
        FetchKind::Native(format) => {
            let laid = native(run, &fetch.path, *format, &bytes);
            settle(run, fetch, content, laid, emit);
        }
        FetchKind::Converted { .. } => {
            let sent = Sent::Bytes(bytes);
            convert(run, Converting { fetch, content, sent, read: LongRead::default() }, emit);
        }
    }
}

pub(crate) fn convert(run: &Run, converting: Converting, emit: &mut Emit<Work>) {
    let Converting { fetch, content, sent, mut read } = converting;
    let end = turned(&mut read, |unfolding| asked(&fetch, &sent, unfolding));
    let changed =
        if matches!(sent, Sent::Path { .. }) { rewritten(run.source.as_ref(), &fetch.path, fetch.stamp) } else { None };
    let end = changed.map_or(end, Err);
    let ready = given(run, &fetch, &mut read);
    if end != Ok(TurnEnd::Paused) {
        return unfold(run, &fetch, content, Unfolded { read, ready, fault: end.err() }, emit);
    }
    gather(run, ready, emit);
    read.turns = read.turns.saturating_add(1);
    note_turns(run, &fetch.path, read.turns.saturating_add(1));
    let weight = weight_of(&sent);
    resend(run, emit, Word::Turn(Box::new(Converting { fetch, content, sent, read })), weight);
}

pub(crate) fn rewritten(source: &dyn Source, path: &str, stamp: Stamp) -> Option<ConvertFault> {
    match source.read(path, 0, 0) {
        Ok(seen) if seen.stamp == stamp => None,
        Ok(_) => Some(ConvertFault::Changed(FILE_CHANGED.to_owned())),
        Err(failure) => Some(ConvertFault::Changed(failure.to_string())),
    }
}

fn given(run: &Run, fetch: &Fetch, read: &mut LongRead) -> Vec<Ready> {
    let mut ready = Vec::new();
    for readout in read.unfolding.inner() {
        read.given = read.given.saturating_add(1);
        ready.extend(inside(run, fetch, read, readout));
    }
    ready
}

fn native(run: &Run, path: &str, format: Format, bytes: &[u8]) -> Result<Laid, ConvertFault> {
    let text = decoded(bytes).ok_or_else(|| ConvertFault::Refused(NOT_TEXT.to_owned()))?;
    let front = if matches!(format, Format::Markdown) { front_matter::read(&text) } else { Ok(FrontMatter::default()) };
    let front = front.unwrap_or_else(|fault| {
        skip(run, path.to_owned(), fault.to_string());
        FrontMatter::default()
    });
    Ok(told(
        run,
        path,
        Laid { converted: native_text(format, &text), fields: front.fields, to_read: Vec::new(), placed: 0 },
    ))
}

fn laid(run: &Run, address: &str, content: ContentHash, readout: Readout) -> Result<Laid, ConvertFault> {
    let told = Told { content, fields: readout.fields, to_read: readout.to_read };
    match readout.body {
        Body::Blocks(blocks) => Ok(laid_out(run, address, blocks, told)),
        Body::Raw(bytes) => match format(&readout.name) {
            Some(Format::Records) | None => Err(ConvertFault::Refused(INSIDE_UNREAD.to_owned())),
            Some(read) => native(run, address, read, &bytes),
        },
        Body::Refused(reason) | Body::Unread(reason) => Err(ConvertFault::Refused(reason)),
    }
}

fn laid_out(run: &Run, address: &str, blocks: Vec<Piece>, of_file: Told) -> Laid {
    let Told { content, fields, to_read } = of_file;
    let ReadTexts { read, placed, left_out } = placed(run, &content, &to_read);
    if left_out > 0 {
        skip(run, address.to_owned(), format!("is left without {left_out} {PAGES_LEFT_OUT}"));
    }
    let converted = sift_convert::converted(&woven(blocks, &read));
    told(run, address, Laid { converted, fields: kept(&fields), to_read, placed })
}

fn placed(run: &Run, content: &ContentHash, to_read: &[PageToRead]) -> ReadTexts {
    let read = read_texts(&run.collection.snapshot(), run.collection.working(), content, to_read, drawing(run));
    checked(run, read, ReadTexts::default())
}

fn draft(run: &Run, content: ContentHash, kind: Option<&ConverterKind>, laid: Laid) -> Derived {
    let noted = Noting { fields: laid.fields.values(), to_read: laid.to_read, placed: laid.placed, kind };
    run.notes.note(content, noted);
    drafted_as(content, laid.converted, laid.fields.values(), run.plan.policy, kind.map(conversion))
}

fn told(run: &Run, address: &str, laid: Laid) -> Laid {
    note_fields(run, address, 1, laid.fields.dropped(), laid.fields.first_dropped());
    laid
}

fn kept(given: &[FieldValue]) -> HeldFields {
    let mut fields = HeldFields::default();
    for field in given.iter().filter(|field| !field.value.trim().is_empty()) {
        fields.hold(&field.name, &field.value);
    }
    fields
}

fn settle(run: &Run, fetch: Fetch, content: ContentHash, laid: Result<Laid, ConvertFault>, emit: &mut Emit<Work>) {
    let laid = match laid {
        Ok(laid) => laid,
        Err(fault) => return fail_conversion(run, &fetch, &content, &[fault]),
    };
    let draft = Some(draft(run, content, fetch.target.kind(), laid));
    gather(run, vec![Ready { entry: held(fetch.path, fetch.stamp, content), draft }], emit);
}

fn unfold(run: &Run, fetch: &Fetch, content: ContentHash, unfolded: Unfolded, emit: &mut Emit<Work>) {
    let Unfolded { read, mut ready, fault } = unfolded;
    let told = read.given > wide(read.left_out.len());
    let faults: Vec<ConvertFault> = read.left_out.into_iter().chain(fault.clone()).collect();
    let empty = || fault.is_none().then(|| Readout::of(Vec::new()));
    let sound = !matches!(fault, Some(ConvertFault::Changed(_)));
    let own = match read.unfolding.own().filter(|_| sound).or_else(empty) {
        Some(Readout { body: Body::Blocks(blocks), fields, to_read, .. }) => {
            whole(run, fetch, content, laid_out(run, &fetch.path, blocks, Told { content, fields, to_read }))
        }
        _ if told => Ready { entry: without_text(run, fetch, fault.as_ref()), draft: None },
        _ => return fail_conversion(run, fetch, &content, &faults),
    };
    if let Some(fault) = &fault {
        cut_short(run, fetch, fault);
    }
    let spent = trial(&fetch.target, &faults).filter(|_| !faults.is_empty());
    let Settled { file, refused } = settled(run, own.entry, spent);
    let entry = if read.turns == 0 { file } else { last(run, file) };
    ready.push(Ready { entry, ..own });
    let refusals = read.refused.into_iter().filter(|_| sound);
    let spoilt = refusals.map(|(name, reason)| spoilt(fetch, &name, reason));
    let rows = spoilt.chain(refused).chain(unread(run, fetch, fault.as_ref()));
    ready.extend(rows.map(|row| Ready { entry: row, draft: None }));
    gather(run, ready, emit);
}

fn whole(run: &Run, fetch: &Fetch, content: ContentHash, laid: Laid) -> Ready {
    let kind = fetch.target.kind();
    let fresh = !fetch.target.nests() || run.claim(&content, kind);
    Ready { entry: read_entry(fetch, content), draft: fresh.then(|| draft(run, content, kind, laid)) }
}

fn without_text(run: &Run, fetch: &Fetch, fault: Option<&ConvertFault>) -> Entry {
    let earlier = located(run, &fetch.path).map(|known| known.entry);
    let Stamp { size, changed } = fetch.stamp;
    earlier
        .filter(|_| fault.is_some_and(ConvertFault::passes))
        .unwrap_or_else(|| Entry { path: fetch.path.clone(), state: State::Held { size, changed, content: None } })
}

fn last(run: &Run, file: Entry) -> Entry {
    locked(&run.done).finals.push(file.clone());
    unsettled(file)
}

fn cut_short(run: &Run, fetch: &Fetch, fault: &ConvertFault) {
    let reason = fault.to_string();
    let cause = if fault.passes() { Cause::Worker } else { Cause::Content };
    run.fail(fetch.path.clone(), reason.clone());
    run.gaps.add(&fetch.path, Gap { place: 0, reason, cause });
}

fn unread(run: &Run, fetch: &Fetch, fault: Option<&ConvertFault>) -> Vec<Entry> {
    if fault.is_some_and(ConvertFault::passes) {
        run.keep_under(&address_inside(fetch, ""));
        return Vec::new();
    }
    vanished(run, &fetch.path)
}

fn spoilt(fetch: &Fetch, name: &str, reason: String) -> Entry {
    let Stamp { size, changed } = RECORD;
    Entry { path: address_inside(fetch, name), state: State::Failed { size, changed, reason, trial: None } }
}

fn read_entry(fetch: &Fetch, content: ContentHash) -> Entry {
    let entry = held(fetch.path.clone(), fetch.stamp, content);
    let Some(kind) = fetch.target.kind().filter(|kind| kind.nests) else { return entry };
    let Stamp { size, changed } = fetch.stamp;
    Entry { state: State::Unfolded { size, changed, content, converter: conversion(kind) }, ..entry }
}

fn inside(run: &Run, fetch: &Fetch, read: &mut LongRead, readout: Readout) -> Option<Ready> {
    let name = readout.name.clone();
    let address = address_inside(fetch, &name);
    let gap = |reason: &str, cause| Gap { place: read.given, reason: reason.to_owned(), cause };
    let replaces = read.refused.remove(&name).is_some();
    let lodged = if replaces { Lodging::Free(None) } else { lodging(run, owner(run, &fetch.path), &address) };
    let known = match lodged {
        Lodging::Free(known) => known.filter(|known| known.state.content().is_some()),
        Lodging::Twice => {
            leave_out(run, fetch, &name, gap(untold(&readout.body).unwrap_or(INSIDE_TWICE), Cause::Content));
            return None;
        }
        Lodging::Taken => {
            leave_out(run, fetch, &name, gap(TAKEN, Cause::Address));
            return None;
        }
    };
    if let Some(cause) = passed_over(run, fetch, read, &readout) {
        run.keep_under(&address);
        leave_out(run, fetch, &name, gap(untold(&readout.body).unwrap_or_default(), cause));
        return None;
    }
    let content = summed(&readout);
    let owed = run.rederiving || run.to_place.content(&content) || drawn_otherwise(run, &content, &readout.to_read);
    if !owed && known.as_ref().is_some_and(|known| known.state.content() == Some(&content)) {
        run.counts.unchanged.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    let laid = match laid(run, &address, content, readout) {
        Ok(laid) => laid,
        Err(fault) => {
            let reason = fault.to_string();
            leave_out(run, fetch, &name, gap(&reason, Cause::Content));
            read.refused.insert(name, reason);
            return None;
        }
    };
    let kind = fetch.target.kind();
    let draft = run.claim(&content, kind).then(|| draft(run, content, kind, laid));
    Some(Ready { entry: held(address, RECORD, content), draft })
}

fn drawn_otherwise(run: &Run, content: &ContentHash, to_read: &[PageToRead]) -> bool {
    if to_read.is_empty() {
        return false;
    }
    let snapshot = run.collection.snapshot();
    let records = snapshot.pages().records(run.collection.working(), content);
    checked(run, records, Vec::new()).iter().any(|record| record.drawing.version != drawing(run))
}

fn untold(body: &Body) -> Option<&str> {
    match body {
        Body::Refused(reason) | Body::Unread(reason) => Some(reason),
        Body::Blocks(_) | Body::Raw(_) => None,
    }
}

fn passed_over(run: &Run, fetch: &Fetch, read: &LongRead, readout: &Readout) -> Option<Cause> {
    match &readout.body {
        Body::Unread(_) => Some(Cause::Worker),
        Body::Refused(_) if read.ended_at(&readout.name) && read_again_to_place(run, fetch) => Some(Cause::Content),
        Body::Refused(_) | Body::Blocks(_) | Body::Raw(_) => None,
    }
}

fn address_inside(fetch: &Fetch, name: &str) -> String {
    format!("{}#{}", fetch.path, escaped(name))
}

fn leave_out(run: &Run, fetch: &Fetch, name: &str, gap: Gap) {
    let Gap { place, reason, cause } = gap;
    let told = format!("holds `{name}`, which is left out: {reason}");
    run.fail(address_inside(fetch, name), reason);
    run.gaps.add(&fetch.path, Gap { place, reason: told, cause });
}

fn summed(readout: &Readout) -> ContentHash {
    let mut writer = Writer::default();
    writer.number(1);
    writer.text("");
    write_content(&mut writer, readout);
    write_to_read(&mut writer, &readout.to_read);
    let content = ContentHash::of(&writer.finish());
    let Body::Raw(_) = readout.body else { return content };
    format(&readout.name).map_or(content, |format| native_content(format, content))
}

fn fail_conversion(run: &Run, fetch: &Fetch, content: &ContentHash, faults: &[ConvertFault]) {
    if !fetch.target.nests() {
        run.claims.fail(content, mishap(run, fetch, faults));
    }
    refuse(run, fetch, faults);
}

fn mishap(run: &Run, fetch: &Fetch, faults: &[ConvertFault]) -> Mishap {
    let ended = |fault: &ConvertFault| matches!(fault.root(), ConvertFault::Ended(_) | ConvertFault::Late(_));
    let passes = |fault: &ConvertFault| fault.passes() || ended(fault) && read_again_to_place(run, fetch);
    Mishap {
        reason: faults.last().map_or_default(ToString::to_string),
        trial: trial(&fetch.target, faults),
        passing: faults.last().is_some_and(passes),
    }
}

fn read_again_to_place(run: &Run, fetch: &Fetch) -> bool {
    let known = located(run, &fetch.path).filter(|_| run.to_place.file(&fetch.path));
    known.is_some_and(|known| known.entry.state.stamp() == Some(fetch.stamp))
}

pub(crate) fn refuse(run: &Run, fetch: &Fetch, faults: &[ConvertFault]) {
    let Some(file) = failed(run, fetch.path.clone(), fetch.stamp, mishap(run, fetch, faults)) else { return };
    let entries = vanished(run, &fetch.path).into_iter().chain(std::iter::once(file));
    locked(&run.done).entries.extend(entries);
}
