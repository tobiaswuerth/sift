use std::collections::{BTreeMap, HashMap};

use sift_core::fields::FieldValue;
use sift_core::fields::{MARK, prefix};
use sift_core::filter::Filter;
use sift_index::snapshot::Snapshot;
use sift_store::failure::Failure;
use sift_store::files::Io;

const MOST_DISTINCT: usize = 10_000;
const COMMON: usize = 5;
const NUMBER_MARKS: &str = "+-.e";

type Counts = BTreeMap<String, HashMap<String, u64>>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub kind: String,
    pub common: Vec<String>,
    pub values: u64,
}

pub fn fields(io: Io<'_>, snapshot: &Snapshot) -> Result<Vec<Field>, Failure> {
    let mut found = Counts::new();
    let mark = MARK.to_string();
    for part in snapshot.parts() {
        let started = part.opened.words.starting(io, &mark, &mut |term| {
            count(&mut found, &term.text, term.held);
            true
        });
        started?;
    }
    Ok(found.into_iter().map(|(name, values)| described(name, &values)).collect())
}

fn count(found: &mut Counts, text: &str, held: u32) {
    let Some((key, value)) = text.strip_prefix(MARK).and_then(|pair| pair.split_once('=')) else { return };
    let values = found.entry(key.to_owned()).or_default();
    if values.len() >= MOST_DISTINCT && !values.contains_key(value) {
        return;
    }
    let count = values.entry(value.to_owned()).or_default();
    *count = count.saturating_add(u64::from(held));
}

fn number(value: &str) -> bool {
    let written = value.chars().all(|letter| letter.is_ascii_digit() || NUMBER_MARKS.contains(letter));
    written && value.parse::<f64>().is_ok()
}

fn described(name: String, values: &HashMap<String, u64>) -> Field {
    let mut ranked: Vec<(&String, &u64)> = values.iter().collect();
    ranked.sort_by(|one, other| other.1.cmp(one.1).then(one.0.cmp(other.0)));
    let numeric = values.keys().all(|value| number(value));
    let dated = values
        .keys()
        .all(|value| value.len() >= 7 && value.chars().all(|letter| letter.is_ascii_digit() || "-:t".contains(letter)));
    let kind = if numeric {
        "number"
    } else if dated {
        "date"
    } else {
        "text"
    };
    let common = ranked.into_iter().take(COMMON).map(|(value, _)| value.clone()).collect();
    Field { name, kind: kind.to_owned(), common, values: u64::try_from(values.len()).unwrap_or(u64::MAX) }
}

pub fn holds(io: Io<'_>, snapshot: &Snapshot, key: &str) -> Result<bool, Failure> {
    let wanted = prefix(key);
    let mut held = false;
    for part in snapshot.parts() {
        let started = part.opened.words.starting(io, &wanted, &mut |_| {
            held = true;
            false
        });
        started?;
        if held {
            break;
        }
    }
    Ok(held)
}

#[must_use]
pub fn chosen(held: Vec<FieldValue>, names: &[String]) -> Vec<FieldValue> {
    let wanted: Vec<String> = names.iter().map(|name| sift_core::words::folded(name.trim())).collect();
    held.into_iter().filter(|field| wanted.contains(&sift_core::words::folded(field.name.trim()))).collect()
}

#[must_use]
pub fn named(filter: &Filter) -> Vec<String> {
    let mut keys = Vec::new();
    let mut waiting = vec![filter];
    while let Some(next) = waiting.pop() {
        match next {
            Filter::Has(key) | Filter::Test { key, .. } => keys.push(sift_core::words::folded(key.trim())),
            Filter::All(all) | Filter::Any(all) => waiting.extend(all),
            Filter::Not(inner) => waiting.push(inner),
        }
    }
    keys.sort_unstable();
    keys.dedup();
    keys
}
