use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use sift_core::fields::FieldValue;
use sift_core::filter::Filter;
use sift_core::num::wide;
use sift_core::words::folded;
use sift_index::columns::{ColumnKind, Summary};
use sift_index::snapshot::Snapshot;

use crate::answer::Scope;
use crate::nearest::nearest;

const COMMON: usize = 5;
const MOST_NAMES_SAID: usize = 20;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub kind: String,
    pub common: Vec<String>,
    pub values: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldList {
    pub fields: Vec<Field>,
    pub more: u64,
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

fn passages(summaries: &[Summary<'_>]) -> u64 {
    summaries.iter().map(|summary| u64::from(summary.held)).sum()
}

#[must_use]
pub fn fields(snapshot: &Snapshot, most: usize) -> FieldList {
    let mut found: BTreeMap<String, Vec<Summary<'_>>> = BTreeMap::new();
    for part in snapshot.parts() {
        let columns = part.opened.rows.columns();
        for name in columns.names() {
            let Some(summary) = columns.summary(&name) else { continue };
            found.entry(name).or_default().push(summary);
        }
    }
    let more = wide(found.len().saturating_sub(most));
    let mut listed: Vec<(String, Vec<Summary<'_>>)> = found.into_iter().collect();
    if more > 0 {
        listed.sort_by_cached_key(|(_, summaries)| Reverse(passages(summaries)));
        listed.truncate(most);
    }
    FieldList { fields: listed.into_iter().map(|(name, summaries)| described(name, &summaries)).collect(), more }
}

#[must_use]
pub fn holds(snapshot: &Snapshot, key: &str) -> bool {
    let name = folded(key.trim());
    snapshot.parts().iter().any(|part| part.opened.rows.columns().holds(&name))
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
    let mut missing: Vec<String> =
        names.iter().map(|name| folded(name.trim())).filter(|name| !known.contains(name)).collect();
    missing.sort_unstable();
    missing.dedup();
    if missing.is_empty() {
        return None;
    }
    let what = match missing.as_slice() {
        [one] => format!("the field `{one}`"),
        many => format!("the fields {}", quoted(many)),
    };
    Some(format!("no searched collection holds {what} the fields name; {}", shown(&known, &missing)))
}

pub(crate) fn known(scopes: &[Scope], wanted: &str) -> String {
    shown(&known_names(scopes), &[wanted.to_owned()])
}

fn shown(known: &BTreeSet<String>, wanted: &[String]) -> String {
    if known.is_empty() {
        return "they hold: none".to_owned();
    }
    if known.len() <= MOST_NAMES_SAID {
        return format!("they hold: {}", known.iter().map(String::as_str).collect::<Vec<&str>>().join(", "));
    }
    let near = nearest(known, wanted, MOST_NAMES_SAID).join(", ");
    format!("they hold {} fields, the nearest by name: {near}", known.len())
}

fn known_names(scopes: &[Scope]) -> BTreeSet<String> {
    let snapshots: Vec<Arc<Snapshot>> = scopes.iter().map(|scope| scope.collection.snapshot()).collect();
    let parts = snapshots.iter().flat_map(|snapshot| snapshot.parts());
    parts.flat_map(|part| part.opened.rows.columns().names()).collect()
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
