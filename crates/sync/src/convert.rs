use std::collections::HashMap;

use sift_convert::{ConvertFault, Converter};
use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::markup::{markdown, plain};
use sift_core::num::{at, thin};
use sift_core::passages::{Passage, Policy, cut};
use sift_core::score::impact;
use sift_core::text::{Converted, headed, key};
use sift_core::words::terms;
use sift_index::lex::Weighted;
use sift_index::rows::{Span, Touched};
use sift_index::segment::{Cut, Derived};
use sift_proto::block::Piece;
use sift_store::manifest::Conversion;

const MOST_TRIES: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Plain,
    Markdown,
    Records,
}

#[must_use]
pub fn format(name: &str) -> Option<Format> {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase())?;
    match extension.as_str() {
        "md" | "markdown" => Some(Format::Markdown),
        "txt" | "text" => Some(Format::Plain),
        "jsonl" | "ndjson" => Some(Format::Records),
        _ => None,
    }
}

#[must_use]
pub fn drafted(hash: ContentHash, converted: Converted, fields: &[FieldValue], policy: Policy) -> Derived {
    drafted_as(hash, converted, fields, policy, None)
}

#[must_use]
pub fn drafted_as(
    hash: ContentHash,
    converted: Converted,
    fields: &[FieldValue],
    policy: Policy,
    convert: Option<Conversion>,
) -> Derived {
    let passages = cut(&converted, policy);
    let lines: Vec<u32> = passages.iter().map(|passage| passage.first_line).collect();
    let unders = converted.unders(&lines);
    let cuts = passages.iter().zip(unders).map(|(passage, under)| words(&converted, passage, &under, policy));
    let cuts = cuts.collect();
    Derived { hash, converted, fields: fields.to_vec(), cuts, convert }
}

pub(crate) fn native_text(format: Format, text: &str) -> Converted {
    if matches!(format, Format::Markdown) { markdown(text) } else { plain(text) }
}

pub(crate) fn convert_blocks(converter: &dyn Converter, name: &str, bytes: &[u8]) -> Result<Vec<Piece>, ConvertFault> {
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

fn words(converted: &Converted, passage: &Passage, under: &[&str], policy: Policy) -> Cut {
    let text = converted.text().get(at(passage.start)..at(passage.end)).unwrap_or_default();
    let mut counts: HashMap<String, u32> = HashMap::new();
    for term in terms(text).into_iter().chain(terms(&under.join(" "))) {
        let held = counts.entry(term).or_default();
        *held = held.saturating_add(1);
    }
    let length = counts.values().sum();
    let weighed =
        counts.into_iter().map(|(word, held)| Weighted { text: word, impact: impact(held, length, policy.target()) });
    let mut terms: Vec<Weighted> = weighed.collect();
    terms.sort_unstable();
    terms.dedup_by(|later, earlier| later.text == earlier.text);
    let key = key(&headed(under, text.strip_suffix('\n').unwrap_or(text)));
    let touched = Touched { first: passage.first_place.clone(), last: passage.last_place.clone() };
    Cut { span: placed(converted, passage), touched, key, terms, marked: passage.marked }
}

fn placed(converted: &Converted, passage: &Passage) -> Span {
    let (first, last) = (converted.start(passage.first_line), converted.start(passage.last_line));
    let tail = converted.text().get(last..at(passage.end)).unwrap_or_default();
    Span {
        content: 0,
        first_line: passage.first_line,
        last_line: passage.last_line,
        from: thin(at(passage.start).saturating_sub(first)),
        to: thin(tail.strip_suffix('\n').unwrap_or(tail).len()),
    }
}
