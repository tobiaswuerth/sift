use std::collections::HashMap;

use sift_core::fields::term as field;
use sift_core::hash::ContentHash;
use sift_core::num::{at, thin};
use sift_core::passages::{Passage, Policy, cut};
use sift_core::score::impact;
use sift_core::text::Converted;
use sift_core::words::terms;
use sift_index::lexicon::Place;
use sift_index::segment::{Cut, Draft};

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
/// The passages of a converted content with their terms; the document's fields count for every passage.
pub fn drafted(hash: ContentHash, converted: Converted, fields: &[(String, String)], policy: Policy) -> Draft {
    let passages = cut(&converted, policy);
    let lines: Vec<u32> = passages.iter().map(|passage| passage.first_line).collect();
    let unders = converted.unders(&lines);
    let cuts = passages
        .iter()
        .zip(unders)
        .map(|(passage, under)| words(&converted, passage, &under.join(" "), (fields, policy)));
    let cuts = cuts.collect();
    Draft { hash, converted, cuts }
}

fn words(
    converted: &Converted,
    passage: &Passage,
    headed: &str,
    (fields, policy): (&[(String, String)], Policy),
) -> Cut {
    let text = converted.text().get(at(passage.start)..at(passage.end)).unwrap_or_default();
    let mut counts: HashMap<String, u32> = HashMap::new();
    for term in terms(text).into_iter().chain(terms(headed)) {
        *counts.entry(term).or_default() += 1;
    }
    let length = counts.values().sum();
    let weighed = counts.into_iter().map(|(term, held)| (term, impact(held, length, policy.target())));
    let mut terms: Vec<(String, u8)> = weighed.collect();
    terms.extend(fields.iter().map(|(key, value)| (field(key, value), 0)));
    terms.sort_unstable();
    terms.dedup_by(|later, earlier| later.0 == earlier.0);
    Cut { place: placed(converted, passage), terms }
}

/// Where a passage lies within its lines: the bytes of its first line before it and of its last line within it.
fn placed(converted: &Converted, passage: &Passage) -> Place {
    let (first, last) = (converted.start(passage.first_line), converted.start(passage.last_line));
    let tail = converted.text().get(last..at(passage.end)).unwrap_or_default();
    Place {
        content: 0,
        first_line: passage.first_line,
        last_line: passage.last_line,
        from: thin(at(passage.start).saturating_sub(first)),
        to: thin(tail.strip_suffix('\n').unwrap_or(tail).len()),
    }
}
