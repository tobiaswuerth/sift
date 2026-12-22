use std::path::Path;

use sift_convert::ConvertFault;
use sift_core::fields::FieldValue;
use sift_core::front_matter;
use sift_core::hash::ContentHash;
use sift_core::text::{Converted, decoded};
use sift_proto::block::Piece;
use sift_sched::chain::Emit;
use sift_store::catalog::{Entry, Stamp, State};
use sift_store::manifest::Conversion;

use crate::convert::{Format, convert_blocks, drafted_as, native_text};
use crate::run::{Run, skip};
use crate::seal::gather;
use crate::work::{Fetch, FetchKind, Ready, Work, held};

const NOT_TEXT: &str = "is not text in UTF-8 or UTF-16: convert it to UTF-8";

struct Readout {
    converted: Converted,
    fields: Vec<FieldValue>,
}

pub(crate) fn convert_text(run: &Run, fetch: Fetch, content: ContentHash, bytes: &[u8], emit: &mut Emit<Work>) {
    let told = match &fetch.target {
        FetchKind::Native(format) => native(run, &fetch.path, *format, bytes),
        FetchKind::Converted { name, converter, .. } => {
            blocks_told(convert_blocks(|| converter.convert(name, bytes.to_vec())))
        }
    };
    settle(run, fetch, content, told, emit);
}

pub(crate) fn convert_file(run: &Run, fetch: Fetch, content: ContentHash, file: &Path, emit: &mut Emit<Work>) {
    let FetchKind::Converted { name, converter, .. } = &fetch.target else { return };
    let told = blocks_told(convert_blocks(|| converter.convert_file(name, file, fetch.stamp.size)));
    settle(run, fetch, content, told, emit);
}

fn native(run: &Run, path: &str, format: Format, bytes: &[u8]) -> Result<Readout, ConvertFault> {
    let text = decoded(bytes).ok_or_else(|| ConvertFault::Refused(NOT_TEXT.to_owned()))?;
    let fields = if matches!(format, Format::Markdown) { front_matter::read(&text) } else { Ok(Vec::new()) };
    let fields = fields.unwrap_or_else(|fault| {
        skip(run, path.to_owned(), fault.to_string());
        Vec::new()
    });
    Ok(Readout { converted: native_text(format, &text), fields })
}

fn blocks_told(read: Result<Vec<Piece>, ConvertFault>) -> Result<Readout, ConvertFault> {
    let blocks = read?;
    Ok(Readout { converted: sift_convert::converted(&blocks), fields: Vec::new() })
}

fn settle(run: &Run, fetch: Fetch, content: ContentHash, told: Result<Readout, ConvertFault>, emit: &mut Emit<Work>) {
    let told = match told {
        Ok(told) => told,
        Err(fault) => return fail_conversion(run, &fetch, &content, fault.to_string()),
    };
    let conversion = fetch.target.kind().map(|kind| Conversion { name: kind.name.clone(), version: kind.version });
    let draft = Some(drafted_as(content, told.converted, &told.fields, run.plan.policy, conversion));
    gather(run, vec![Ready { entry: held(fetch.path, fetch.stamp, content), draft }], emit);
}

fn fail_conversion(run: &Run, fetch: &Fetch, content: &ContentHash, reason: String) {
    let Stamp { size, changed } = fetch.stamp;
    run.claims.fail(content, &reason);
    run.fail(fetch.path.clone(), reason.clone());
    run.note(Entry { path: fetch.path.clone(), state: State::Failed { size, changed, reason } });
}
