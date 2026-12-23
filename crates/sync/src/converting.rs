use std::path::Path;
use std::sync::atomic::Ordering;

use sift_convert::ConvertFault;
use sift_core::fields::{FieldValue, HeldFields};
use sift_core::front_matter::{self, FrontMatter};
use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::text::{Converted, decoded};
use sift_core::wire::Writer;
use sift_proto::readout::{Body, Readout, write_content};
use sift_sched::chain::Emit;
use sift_store::catalog::{Entry, Stamp, State};

use crate::addresses::Owner;
use crate::claims::Mishap;
use crate::convert::{Format, drafted_as, format, native_text, retried};
use crate::gaps::{Cause, Gap};
use crate::run::{RECORD, Run, located, note_fields, of_record, owner, skip};
use crate::seal::gather;
use crate::standing::{Settled, settled, vanished};
use crate::trials::{conversion, trial};
use crate::work::{Fetch, FetchKind, Ready, Work, held};

pub(crate) const TAKEN: &str = "its address is also another document's: rename the file or give the record another id";
const NOT_TEXT: &str = "is not text in UTF-8 or UTF-16: convert it to UTF-8";
const INSIDE_TWICE: &str = "is held twice under one name by its file: only the first is read";
const INSIDE_UNREAD: &str = "is not a format sift reads inside another file: unpack it";

struct Laid {
    converted: Converted,
    fields: HeldFields,
}

pub(crate) enum Lodging {
    Free(Option<Entry>),
    Twice,
    Taken,
}

pub(crate) fn escaped(id: &str) -> String {
    id.replace('%', "%25").replace(':', "%3A").replace('#', "%23")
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

pub(crate) fn convert_text(run: &Run, fetch: Fetch, content: ContentHash, bytes: &[u8], emit: &mut Emit<Work>) {
    let read = match &fetch.target {
        FetchKind::Native(format) => {
            let laid = native(run, &fetch.path, *format, bytes);
            return settle(run, fetch, content, laid, emit);
        }
        FetchKind::Converted { name, converter, .. } => retried(|| converter.convert(name, bytes.to_vec())),
    };
    unfold(run, &fetch, content, read, emit);
}

pub(crate) fn convert_file(run: &Run, fetch: &Fetch, content: ContentHash, file: &Path, emit: &mut Emit<Work>) {
    let FetchKind::Converted { name, converter, .. } = &fetch.target else { return };
    let read = retried(|| converter.convert_file(name, file, fetch.stamp.size));
    unfold(run, fetch, content, read, emit);
}

fn native(run: &Run, path: &str, format: Format, bytes: &[u8]) -> Result<Laid, ConvertFault> {
    let text = decoded(bytes).ok_or_else(|| ConvertFault::Refused(NOT_TEXT.to_owned()))?;
    let front = if matches!(format, Format::Markdown) { front_matter::read(&text) } else { Ok(FrontMatter::default()) };
    let front = front.unwrap_or_else(|fault| {
        skip(run, path.to_owned(), fault.to_string());
        FrontMatter::default()
    });
    Ok(told(run, path, Laid { converted: native_text(format, &text), fields: front.fields }))
}

fn laid(run: &Run, address: &str, readout: Readout) -> Result<Laid, ConvertFault> {
    match readout.body {
        Body::Blocks(blocks) => {
            let fields = kept(&readout.fields);
            Ok(told(run, address, Laid { converted: sift_convert::converted(&blocks), fields }))
        }
        Body::Raw(bytes) => match format(&readout.name) {
            Some(Format::Records) | None => Err(ConvertFault::Refused(INSIDE_UNREAD.to_owned())),
            Some(read) => native(run, address, read, &bytes),
        },
        Body::Refused(reason) => Err(ConvertFault::Refused(reason)),
    }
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
        Err(fault) => return fail_conversion(run, &fetch, &content, &fault),
    };
    let derived = fetch.target.kind().map(conversion);
    let draft = Some(drafted_as(content, laid.converted, laid.fields.values(), run.plan.policy, derived));
    gather(run, vec![Ready { entry: held(fetch.path, fetch.stamp, content), draft }], emit);
}

fn unfold(
    run: &Run,
    fetch: &Fetch,
    content: ContentHash,
    read: Result<Vec<Readout>, ConvertFault>,
    emit: &mut Emit<Work>,
) {
    let mut readouts = match read {
        Ok(readouts) => readouts.into_iter(),
        Err(fault) => return fail_conversion(run, fetch, &content, &fault),
    };
    let whole = readouts.next().unwrap_or_else(|| Readout::of(Vec::new()));
    let kind = fetch.target.kind();
    let laid = match laid(run, &fetch.path, whole) {
        Ok(laid) => laid,
        Err(fault) => return fail_conversion(run, fetch, &content, &fault),
    };
    let fresh = kind.is_none_or(|kind| !kind.nests) || run.claim(&content, kind);
    let derived = kind.map(conversion);
    let draft = fresh.then(|| drafted_as(content, laid.converted, laid.fields.values(), run.plan.policy, derived));
    let mut ready: Vec<Ready> =
        (0..).zip(readouts).filter_map(|(place, readout)| inside(run, fetch, place, readout)).collect();
    let Settled { file, refused } = settled(run, held(fetch.path.clone(), fetch.stamp, content));
    ready.push(Ready { entry: file, draft });
    ready.extend(refused.into_iter().chain(vanished(run, &fetch.path)).map(|entry| Ready { entry, draft: None }));
    gather(run, ready, emit);
}

fn inside(run: &Run, fetch: &Fetch, place: u64, readout: Readout) -> Option<Ready> {
    let name = readout.name.clone();
    let address = address_inside(fetch, &name);
    let gap = |reason: &str, cause| Gap { place, reason: reason.to_owned(), cause };
    let known = match lodging(run, owner(run, &fetch.path), &address) {
        Lodging::Free(known) => known.filter(|known| known.state.content().is_some()),
        Lodging::Twice => return refuse_inside(run, fetch, &name, None, gap(INSIDE_TWICE, Cause::Content)),
        Lodging::Taken => return refuse_inside(run, fetch, &name, None, gap(TAKEN, Cause::Address)),
    };
    let content = summed(&readout);
    if !run.rederiving && known.as_ref().is_some_and(|known| known.state.content() == Some(&content)) {
        run.counts.unchanged.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    let laid = match laid(run, &address, readout) {
        Ok(laid) => laid,
        Err(fault) => return refuse_inside(run, fetch, &name, known, gap(&fault.to_string(), Cause::Content)),
    };
    let kind = fetch.target.kind();
    let derived = kind.map(conversion);
    let draft = run
        .claim(&content, kind)
        .then(|| drafted_as(content, laid.converted, laid.fields.values(), run.plan.policy, derived));
    Some(Ready { entry: held(address, RECORD, content), draft })
}

fn address_inside(fetch: &Fetch, name: &str) -> String {
    format!("{}#{}", fetch.path, escaped(name))
}

fn refuse_inside(run: &Run, fetch: &Fetch, name: &str, known: Option<Entry>, gap: Gap) -> Option<Ready> {
    let Gap { place, reason, cause } = gap;
    let told = format!("holds `{name}`, which is left out: {reason}");
    run.fail(address_inside(fetch, name), reason);
    run.gaps.add(&fetch.path, Gap { place, reason: told, cause });
    known.map(|known| Ready { entry: Entry { state: State::Gone, ..known }, draft: None })
}

fn summed(readout: &Readout) -> ContentHash {
    let mut writer = Writer::default();
    writer.number(1);
    writer.text("");
    write_content(&mut writer, readout);
    ContentHash::of(&writer.finish())
}

fn fail_conversion(run: &Run, fetch: &Fetch, content: &ContentHash, fault: &ConvertFault) {
    run.claims.fail(content, Mishap { reason: fault.to_string(), trial: trial(&fetch.target, fault) });
    refuse(run, fetch, fault);
}

pub(crate) fn refuse(run: &Run, fetch: &Fetch, fault: &ConvertFault) {
    let Stamp { size, changed } = fetch.stamp;
    let (reason, trial) = (fault.to_string(), trial(&fetch.target, fault));
    run.fail(fetch.path.clone(), reason.clone());
    let file = Entry { path: fetch.path.clone(), state: State::Failed { size, changed, reason, trial } };
    let entries = vanished(run, &fetch.path).into_iter().chain(std::iter::once(file));
    locked(&run.done).entries.extend(entries);
}
