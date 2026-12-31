use std::sync::atomic::Ordering;

use sift_convert::{ConvertFault, FILE_CHANGED, TurnEnd};
use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::wide;
use sift_core::page::PageToRead;
use sift_core::wire::Writer;
use sift_proto::converting::Sent;
use sift_proto::page::write_to_read;
use sift_proto::readout::{Body, Readout, write_content};
use sift_sched::chain::Emit;
use sift_store::catalog::{Entry, Stamp, State};

use crate::addresses::{Owner, shared_address};
use crate::attempts::{LongRead, turned};
use crate::claims::Mishap;
use crate::convert::{format, native_content};
use crate::drafting::{Inner, Native, PagedParts, Parts, PartsLaid, kept, laid, native, told};
use crate::gaps::{Cause, Gap};
use crate::holding::{blocks_draft, draft};
use crate::listed_hold::meet;
use crate::run::{Run, checked, drawing, entered_since, located, note_turns, owner, resend};
use crate::seal::gather;
use crate::source::Source;
use crate::standing::{Settled, failed, settled, unsettled, vanished};
use crate::trials::{conversion, trial};
use crate::within::{RECORD, inside_of, of_record};
use crate::work::{Converting, Fetch, FetchKind, Ready, Word, Work, asked, entered, weight_of};

pub(crate) const MOST_FILE: u64 = 64 << 20;
pub(crate) const TAKEN: &str = "its address is also another document's: rename the file or give the record another id";
const INSIDE_TWICE: &str = "is held twice under one name by its file: only the first is read";

struct Unfolded {
    read: LongRead,
    ready: Vec<Ready>,
    fault: Option<ConvertFault>,
}

pub(crate) enum Lodging {
    Free(Option<Entry>),
    Twice,
    Taken,
}

pub(crate) fn lodging(run: &Run, owner: Owner, address: &str) -> Lodging {
    let file = owner == Owner::FILE;
    let refused = |record: bool| if record == file { Lodging::Taken } else { Lodging::Twice };
    if let Some(known) = located(run, address) {
        let record = of_record(&known.entry);
        let free = record != file && run.mark(&known);
        return if free { Lodging::Free(Some(known.entry)) } else { refused(record) };
    }
    let Some(shared) = shared_address(address) else { return Lodging::Free(None) };
    if let Some(holder) = run.addresses.take(shared, owner) {
        return refused(holder != Owner::FILE);
    }
    let Some(entered) = entered_since(run, address) else { return Lodging::Free(None) };
    run.addresses.forget(shared);
    refused(of_record(&entered))
}

pub(crate) fn read_text(run: &Run, fetch: Fetch, content: ContentHash, bytes: Vec<u8>, emit: &mut Emit<Work>) {
    match &fetch.target {
        FetchKind::Native(format) => {
            let laid = native(run, &fetch.path, Native { content, convert: None, format: *format, bytes: &bytes });
            pass_on(run, fetch, content, laid, emit);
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

fn pass_on(
    run: &Run,
    fetch: Fetch,
    content: ContentHash,
    laid: Result<PartsLaid, ConvertFault>,
    emit: &mut Emit<Work>,
) {
    let laid = match laid {
        Ok(laid) => laid,
        Err(fault) => return fail_conversion(run, &fetch, &content, &[fault]),
    };
    let entry = entered(fetch.path, fetch.stamp, content);
    let draft = draft(run, &entry, laid);
    gather(run, vec![Ready { entry: Some(entry), draft }], emit);
}

fn unfold(run: &Run, fetch: &Fetch, content: ContentHash, unfolded: Unfolded, emit: &mut Emit<Work>) {
    let Unfolded { read, mut ready, fault } = unfolded;
    let given = read.given > wide(read.left_out.len());
    let faults: Vec<ConvertFault> = read.left_out.into_iter().chain(fault.clone()).collect();
    let empty = || fault.is_none().then(|| Readout::of(Vec::new()));
    let sound = !matches!(fault, Some(ConvertFault::Changed(_)));
    let own = match read.unfolding.own().filter(|_| sound).or_else(empty) {
        Some(Readout { body: Body::Blocks(blocks), fields, to_read, .. }) => {
            let convert = fetch.target.kind().map(conversion);
            let fields = told(run, &fetch.path, kept(&fields));
            whole(run, fetch, PagedParts { parts: Parts { content, convert, blocks, fields }, to_read })
        }
        _ if given => Ready { entry: Some(without_text(run, fetch, fault.as_ref())), draft: None },
        _ => return fail_conversion(run, fetch, &content, &faults),
    };
    if let Some(fault) = &fault {
        cut_short(run, fetch, fault);
    }
    let spent = trial(&fetch.target, &faults).filter(|_| !faults.is_empty());
    let Ready { entry, draft } = own;
    let Some(Settled { file, refused }) = entry.map(|entry| settled(run, entry, spent)) else { return };
    let row = if read.turns == 0 { file } else { last(run, file) };
    if row.state.stamp() != Some(fetch.stamp) {
        run.held_paths.note_stamp(&fetch.path, fetch.stamp);
    }
    ready.push(Ready { entry: Some(row), draft });
    let refusals = read.refused.into_iter().filter(|_| sound);
    let spoilt = refusals.map(|(name, reason)| spoilt(fetch, &name, reason));
    let rows = spoilt.chain(refused).chain(unread(run, fetch, fault.as_ref()));
    ready.extend(rows.map(|other| Ready { entry: Some(other), draft: None }));
    gather(run, ready, emit);
}

fn whole(run: &Run, fetch: &Fetch, told: PagedParts) -> Ready {
    let PagedParts { parts, to_read } = told;
    let content = parts.content;
    let fresh = !fetch.target.nests() || run.claim(&content, fetch.target.kind());
    let entry = read_entry(fetch, content);
    let draft = fresh.then(|| blocks_draft(run, &entry, parts, to_read)).flatten();
    Ready { entry: Some(entry), draft }
}

fn without_text(run: &Run, fetch: &Fetch, fault: Option<&ConvertFault>) -> Entry {
    let earlier = located(run, &fetch.path).map(|known| known.entry);
    let Stamp { size, changed } = fetch.stamp;
    earlier
        .filter(|_| fault.is_some_and(ConvertFault::passes))
        .unwrap_or_else(|| Entry { path: fetch.path.clone(), state: State::Entered { size, changed, content: None } })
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
        run.spared.keep_under(&address_inside(fetch, ""));
        return Vec::new();
    }
    vanished(run, &fetch.path)
}

fn spoilt(fetch: &Fetch, name: &str, reason: String) -> Entry {
    let Stamp { size, changed } = RECORD;
    Entry { path: address_inside(fetch, name), state: State::Failed { size, changed, reason, trial: None } }
}

fn read_entry(fetch: &Fetch, content: ContentHash) -> Entry {
    let entry = entered(fetch.path.clone(), fetch.stamp, content);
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
        run.spared.keep_under(&address);
        leave_out(run, fetch, &name, gap(untold(&readout.body).unwrap_or_default(), cause));
        return None;
    }
    let content = summed(&readout);
    let owed = run.rederiving || pages_owed(run, &content, &readout.to_read);
    if !owed && known.as_ref().is_some_and(|known| known.state.content() == Some(&content)) {
        run.counts.unchanged.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    meet_inside(run, fetch, &address, &readout.to_read);
    let kind = fetch.target.kind();
    let inner = Inner { address: &address, content, convert: kind.map(conversion) };
    let laid = match laid(run, &inner, readout) {
        Ok(laid) => laid,
        Err(fault) => {
            let reason = fault.to_string();
            leave_out(run, fetch, &name, gap(&reason, Cause::Content));
            read.refused.insert(name, reason);
            return None;
        }
    };
    let entry = entered(address, RECORD, content);
    let draft = run.claim(&content, kind).then(|| draft(run, &entry, laid)).flatten();
    Some(Ready { entry: Some(entry), draft })
}

fn meet_inside(run: &Run, fetch: &Fetch, address: &str, to_read: &[PageToRead]) {
    meet(run, address);
    if !to_read.is_empty() {
        run.held_paths.note_stamp(&fetch.path, fetch.stamp);
    }
}

fn pages_owed(run: &Run, content: &ContentHash, to_read: &[PageToRead]) -> bool {
    let (snapshot, io) = (run.collection.snapshot(), run.collection.working());
    if checked(run, run.owed.still(&snapshot, io, content), false) {
        return true;
    }
    if to_read.is_empty() || run.plan.readers.is_none() {
        return false;
    }
    let records = snapshot.pages().records(io, content);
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
        Body::Refused(_) if read.ended_at(&readout.name) && read_again_for_its_pages(run, fetch) => {
            Some(Cause::Content)
        }
        Body::Refused(_) | Body::Blocks(_) | Body::Raw(_) => None,
    }
}

fn address_inside(fetch: &Fetch, name: &str) -> String {
    inside_of(&fetch.path, name)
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
    let passes = |fault: &ConvertFault| fault.passes() || ended(fault) && read_again_for_its_pages(run, fetch);
    Mishap {
        reason: faults.last().map_or_default(ToString::to_string),
        trial: trial(&fetch.target, faults),
        passing: faults.last().is_some_and(passes),
    }
}

fn read_again_for_its_pages(run: &Run, fetch: &Fetch) -> bool {
    let known = located(run, &fetch.path).filter(|_| run.owed.file(&fetch.path));
    known.is_some_and(|known| known.entry.state.stamp() == Some(fetch.stamp))
}

pub(crate) fn refuse(run: &Run, fetch: &Fetch, faults: &[ConvertFault]) {
    let Some(file) = failed(run, fetch.path.clone(), fetch.stamp, mishap(run, fetch, faults)) else { return };
    let entries = vanished(run, &fetch.path).into_iter().chain(std::iter::once(file));
    locked(&run.done).entries.extend(entries);
}
