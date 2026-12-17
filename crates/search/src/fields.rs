use std::collections::{BTreeMap, HashMap};

use sift_core::fields::{MARK, prefix};
use sift_core::filter::Filter;
use sift_index::snapshot::Snapshot;

const MOST_DISTINCT: usize = 10_000;
const COMMON: usize = 5;

/// A field the documents of a collection hold: its kind, its most common values and how many values it has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub kind: String,
    pub common: Vec<String>,
    pub values: u64,
}

/// The fields of a state, from the field terms of its segments' dictionaries; values are counted by passage.
#[must_use]
pub fn fields(snapshot: &Snapshot) -> Vec<Field> {
    let mut found: BTreeMap<String, HashMap<String, u64>> = BTreeMap::new();
    let mark = MARK.to_string();
    for part in snapshot.parts() {
        for (term, held) in part.opened.lexicon.starting(&mark) {
            let Some((key, value)) = term.strip_prefix(MARK).and_then(|pair| pair.split_once('=')) else { continue };
            let values = found.entry(key.to_owned()).or_default();
            if values.len() < MOST_DISTINCT || values.contains_key(value) {
                *values.entry(value.to_owned()).or_default() += u64::from(held);
            }
        }
    }
    found.into_iter().map(|(name, values)| described(name, &values)).collect()
}

fn described(name: String, values: &HashMap<String, u64>) -> Field {
    let mut ranked: Vec<(&String, &u64)> = values.iter().collect();
    ranked.sort_by(|one, other| other.1.cmp(one.1).then(one.0.cmp(other.0)));
    let numeric = values.keys().all(|value| value.parse::<f64>().is_ok());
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

/// Whether any segment of a state holds a value of the field.
#[must_use]
pub fn holds(snapshot: &Snapshot, key: &str) -> bool {
    let wanted = prefix(key);
    snapshot.parts().iter().any(|part| part.opened.lexicon.starting(&wanted).next().is_some())
}

/// The fields a filter names, each once.
#[must_use]
pub fn named(filter: &Filter) -> Vec<String> {
    let mut keys = Vec::new();
    let mut waiting = vec![filter];
    while let Some(filter) = waiting.pop() {
        match filter {
            Filter::Has(key) | Filter::Test { key, .. } => keys.push(sift_core::words::folded(key.trim())),
            Filter::All(all) | Filter::Any(all) => waiting.extend(all),
            Filter::Not(inner) => waiting.push(inner),
        }
    }
    keys.sort_unstable();
    keys.dedup();
    keys
}
