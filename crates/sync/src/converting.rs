use std::path::Path;
use std::sync::atomic::Ordering;

use sift_convert::{ConvertFault, ConverterKind};
use sift_core::fields::{FieldValue, keep};
use sift_core::front_matter;
use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::text::{Converted, decoded};
use sift_core::wire::Writer;
use sift_proto::readout::{Body, Readout, write_readouts};
use sift_sched::chain::Emit;
use sift_store::catalog::{Entry, Stamp, State};
use sift_store::manifest::Conversion;

use crate::convert::{Format, drafted_as, format, native_text, retried};
use crate::run::{Run, Sighting, Sort, skip};
use crate::seal::gather;
use crate::work::{Fetch, FetchKind, Ready, Work, held};

pub(crate) const RECORD: Stamp = Stamp { size: u64::MAX, changed: u64::MAX };
pub(crate) const TAKEN: &str = "its address is also another document's: rename the file or give the record another id";
const NOT_TEXT: &str = "is not text in UTF-8 or UTF-16: convert it to UTF-8";
const INSIDE_TWICE: &str = "is held twice under one name by its file: only the first is read";
const INSIDE_UNREAD: &str = "is not a format sift reads inside another file: unpack it";

struct Laid {
    converted: Converted,
    fields: Vec<FieldValue>,
}

pub(crate) enum Lodging {
    Free(Option<Entry>),
    Twice,
    Taken,
}

pub(crate) fn escaped(id: &str) -> String {
    id.replace('%', "%25").replace(':', "%3A").replace('#', "%23")
}

pub(crate) fn lodging(run: &Run, file: &str, address: &str) -> Lodging {
    let hash = ContentHash::of(address.as_bytes()).short();
    let known = match run.see(address, Sort::Record) {
        Sighting::Found(entry) => Some(entry),
        Sighting::Missing => None,
        Sighting::Again => {
            let own = locked(&run.records).get(&hash).is_some_and(|source| source == file);
            return if own { Lodging::Twice } else { Lodging::Taken };
        }
    };
    if known.as_ref().is_some_and(|known| known.state.stamp() != Some(RECORD)) {
        return Lodging::Taken;
    }
    locked(&run.records).insert(hash, file.to_owned());
    Lodging::Free(known)
}

pub(crate) fn convert_text(run: &Run, fetch: Fetch, content: ContentHash, bytes: &[u8], emit: &mut Emit<Work>) {
    let read = match &fetch.target {
        FetchKind::Native(format) => {
            let laid = native(run, &fetch.path, *format, bytes);
            return settle(run, fetch, content, laid, emit);
        }
        FetchKind::Converted { name, converter, .. } => retried(|| converter.convert(name, bytes.to_vec())),
    };
    unfold(run, fetch, content, read, emit);
}

pub(crate) fn convert_file(run: &Run, fetch: Fetch, content: ContentHash, file: &Path, emit: &mut Emit<Work>) {
    let FetchKind::Converted { name, converter, .. } = &fetch.target else { return };
    let read = retried(|| converter.convert_file(name, file, fetch.stamp.size));
    unfold(run, fetch, content, read, emit);
}

fn native(run: &Run, path: &str, format: Format, bytes: &[u8]) -> Result<Laid, ConvertFault> {
    let text = decoded(bytes).ok_or_else(|| ConvertFault::Refused(NOT_TEXT.to_owned()))?;
    let fields = if matches!(format, Format::Markdown) { front_matter::read(&text) } else { Ok(Vec::new()) };
    let fields = fields.unwrap_or_else(|fault| {
        skip(run, path.to_owned(), fault.to_string());
        Vec::new()
    });
    Ok(Laid { converted: native_text(format, &text), fields })
}

fn laid(run: &Run, address: &str, readout: Readout) -> Result<Laid, ConvertFault> {
    match readout.body {
        Body::Blocks(blocks) => Ok(Laid { converted: sift_convert::converted(&blocks), fields: kept(&readout.fields) }),
        Body::Raw(bytes) => match format(&readout.name) {
            Some(Format::Records) | None => Err(ConvertFault::Refused(INSIDE_UNREAD.to_owned())),
            Some(read) => native(run, address, read, &bytes),
        },
        Body::Refused(reason) => Err(ConvertFault::Refused(reason)),
    }
}

fn kept(given: &[FieldValue]) -> Vec<FieldValue> {
    let mut fields = Vec::new();
    for field in given {
        keep(&mut fields, &field.name, &field.value);
    }
    fields
}

fn conversion(kind: &ConverterKind) -> Conversion {
    Conversion { name: kind.name.clone(), version: kind.version }
}

fn settle(run: &Run, fetch: Fetch, content: ContentHash, laid: Result<Laid, ConvertFault>, emit: &mut Emit<Work>) {
    let laid = match laid {
        Ok(laid) => laid,
        Err(fault) => return fail_conversion(run, &fetch, &content, fault.to_string()),
    };
    let derived = fetch.target.kind().map(conversion);
    let draft = Some(drafted_as(content, laid.converted, &laid.fields, run.plan.policy, derived));
    gather(run, vec![Ready { entry: held(fetch.path, fetch.stamp, content), draft }], emit);
}

fn unfold(
    run: &Run,
    fetch: Fetch,
    content: ContentHash,
    read: Result<Vec<Readout>, ConvertFault>,
    emit: &mut Emit<Work>,
) {
    let mut readouts = match read {
        Ok(readouts) => readouts.into_iter(),
        Err(fault) => return fail_conversion(run, &fetch, &content, fault.to_string()),
    };
    let whole = readouts.next().unwrap_or_else(|| Readout::of(Vec::new()));
    let kind = fetch.target.kind();
    let laid = match laid(run, &fetch.path, whole) {
        Ok(laid) => laid,
        Err(fault) => return fail_conversion(run, &fetch, &content, fault.to_string()),
    };
    let fresh = kind.is_none_or(|kind| !kind.nests) || run.claim(&content, kind);
    let derived = kind.map(conversion);
    let draft = fresh.then(|| drafted_as(content, laid.converted, &laid.fields, run.plan.policy, derived));
    let within: Vec<Ready> = readouts.filter_map(|readout| inside(run, &fetch, readout)).collect();
    let mut ready = vec![Ready { entry: held(fetch.path, fetch.stamp, content), draft }];
    ready.extend(within);
    gather(run, ready, emit);
}

fn inside(run: &Run, fetch: &Fetch, mut readout: Readout) -> Option<Ready> {
    let address = format!("{}#{}", fetch.path, escaped(&readout.name));
    let known = match lodging(run, &fetch.path, &address) {
        Lodging::Free(known) => known,
        Lodging::Twice => return refuse_inside(run, address, INSIDE_TWICE),
        Lodging::Taken => return refuse_inside(run, address, TAKEN),
    };
    let content = summed(&mut readout);
    if !run.rederiving && known.is_some_and(|known| known.state.content() == Some(&content)) {
        run.counts.unchanged.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    let laid = match laid(run, &address, readout) {
        Ok(laid) => laid,
        Err(fault) => return refuse_inside(run, address, &fault.to_string()),
    };
    let kind = fetch.target.kind();
    let derived = kind.map(conversion);
    let draft =
        run.claim(&content, kind).then(|| drafted_as(content, laid.converted, &laid.fields, run.plan.policy, derived));
    Some(Ready { entry: held(address, RECORD, content), draft })
}

fn refuse_inside(run: &Run, address: String, reason: &str) -> Option<Ready> {
    run.fail(address, reason.to_owned());
    None
}

fn summed(readout: &mut Readout) -> ContentHash {
    let name = std::mem::take(&mut readout.name);
    let mut writer = Writer::default();
    write_readouts(&mut writer, std::slice::from_ref(readout));
    readout.name = name;
    ContentHash::of(&writer.finish())
}

fn fail_conversion(run: &Run, fetch: &Fetch, content: &ContentHash, reason: String) {
    let Stamp { size, changed } = fetch.stamp;
    run.claims.fail(content, &reason);
    run.fail(fetch.path.clone(), reason.clone());
    run.note(Entry { path: fetch.path.clone(), state: State::Failed { size, changed, reason } });
}
