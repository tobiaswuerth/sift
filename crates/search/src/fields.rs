use std::collections::{BTreeMap, HashMap};

use sift_core::fields::FieldValue;
use sift_core::filter::Filter;
use sift_core::num::wide;
use sift_core::words::folded;
use sift_index::columns::{ColumnKind, Summary};
use sift_index::snapshot::Snapshot;

use crate::answer::Scope;

const COMMON: usize = 5;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub kind: String,
    pub common: Vec<String>,
    pub values: u64,
}

fn summed(summaries: &[Summary<'_>]) -> HashMap<String, u64> {
    let mut sums: HashMap<String, u64> = HashMap::new();
    for counted in summaries.iter().flat_map(|summary| summary.listed) {
        let sum = sums.entry(counted.value.clone()).or_default();
        *sum = sum.saturating_add(counted.count);
    }
    sums
}

fn described(name: String, summaries: &[Summary<'_>]) -> Field {
    let sums = summed(summaries);
    let mut ranked: Vec<(&String, &u64)> = sums.iter().collect();
    ranked.sort_unstable_by(|one, other| other.1.cmp(one.1).then_with(|| one.0.cmp(other.0)));
    let common = ranked.into_iter().take(COMMON).map(|(value, _)| value.clone()).collect();
    let whole = summaries.iter().all(|summary| summary.distinct == wide(summary.listed.len()));
    let most = summaries.iter().map(|summary| summary.distinct).max().unwrap_or(0);
    let values = if whole { wide(sums.len()) } else { most };
    let kind = summaries.iter().map(|summary| summary.kind).reduce(ColumnKind::joined).map_or("", ColumnKind::name);
    Field { name, kind: kind.to_owned(), common, values }
}

#[must_use]
pub fn fields(snapshot: &Snapshot) -> Vec<Field> {
    let mut found: BTreeMap<String, Vec<Summary<'_>>> = BTreeMap::new();
    for part in snapshot.parts() {
        let columns = part.opened.rows.columns();
        for name in columns.names() {
            let Some(summary) = columns.summary(&name).filter(|summary| summary.distinct > 0) else { continue };
            found.entry(name).or_default().push(summary);
        }
    }
    found.into_iter().map(|(name, summaries)| described(name, &summaries)).collect()
}

#[must_use]
pub fn holds(snapshot: &Snapshot, key: &str) -> bool {
    let name = folded(key.trim());
    snapshot.parts().iter().any(|part| part.opened.rows.columns().holds(&name) == Some(true))
}

#[must_use]
pub fn chosen(held: Vec<FieldValue>, names: &[String]) -> Vec<FieldValue> {
    let wanted: Vec<String> = names.iter().map(|name| folded(name.trim())).collect();
    held.into_iter().filter(|field| wanted.contains(&folded(field.name.trim()))).collect()
}

pub(crate) fn unknown(scopes: &[Scope], names: &[String]) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    let known = known_names(scopes);
    let held: Vec<String> = known.iter().map(|name| folded(name.trim())).collect();
    let mut missing: Vec<String> =
        names.iter().map(|name| folded(name.trim())).filter(|name| !held.contains(name)).collect();
    missing.sort_unstable();
    missing.dedup();
    if missing.is_empty() {
        return None;
    }
    let what = match missing.as_slice() {
        [one] => format!("the field `{one}`"),
        many => format!("the fields {}", quoted(many)),
    };
    Some(format!("no searched collection holds {what} the fields name; they hold: {}", shown(&known)))
}

pub(crate) fn known(scopes: &[Scope]) -> String {
    shown(&known_names(scopes))
}

fn shown(known: &[String]) -> String {
    if known.is_empty() { "none".to_owned() } else { known.join(", ") }
}

fn known_names(scopes: &[Scope]) -> Vec<String> {
    let mut known: Vec<String> =
        scopes.iter().flat_map(|scope| fields(&scope.collection.snapshot())).map(|field| field.name).collect();
    known.sort_unstable();
    known.dedup();
    known
}

fn quoted(names: &[String]) -> String {
    names.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ")
}

#[must_use]
pub fn named(filter: &Filter) -> Vec<String> {
    let mut keys = Vec::new();
    let mut waiting = vec![filter];
    while let Some(next) = waiting.pop() {
        match next {
            Filter::Has(key) | Filter::Test { key, .. } => keys.push(folded(key.trim())),
            Filter::Marked => {}
            Filter::All(all) | Filter::Any(all) => waiting.extend(all),
            Filter::Not(inner) => waiting.push(inner),
        }
    }
    keys.sort_unstable();
    keys.dedup();
    keys
}
