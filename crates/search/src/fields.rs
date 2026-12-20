use std::collections::{BTreeMap, HashMap};

use sift_core::fields::FieldValue;
use sift_core::filter::Filter;
use sift_core::time::Deadline;
use sift_core::words::folded;
use sift_index::snapshot::Snapshot;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::answer::{Refusal, Scope};

const MOST_DISTINCT: usize = 10_000;
const COMMON: usize = 5;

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
    let mut kinds: BTreeMap<String, String> = BTreeMap::new();
    for part in snapshot.parts() {
        let columns = part.opened.rows.columns();
        for name in columns.names() {
            let kind = columns.kind_name(&name).unwrap_or("text").to_owned();
            merge_kind(&mut kinds, &name, &kind);
            columns.each_value(io, &name, &mut |value| {
                count_value(&mut found, &name, value, 1);
            })?;
        }
    }
    Ok(found.into_iter().map(|(name, values)| described(name, &values, &kinds)).collect())
}

fn merge_kind(kinds: &mut BTreeMap<String, String>, name: &str, kind: &str) {
    let held = kinds.entry(name.to_owned()).or_insert_with(|| kind.to_owned());
    if held.as_str() != kind {
        "text".clone_into(held);
    }
}

fn count_value(found: &mut Counts, key: &str, value: &str, held: u32) {
    let values = found.entry(key.to_owned()).or_default();
    if values.len() >= MOST_DISTINCT && !values.contains_key(value) {
        return;
    }
    let count = values.entry(value.to_owned()).or_default();
    *count = count.saturating_add(u64::from(held));
}

fn described(name: String, values: &HashMap<String, u64>, kinds: &BTreeMap<String, String>) -> Field {
    let mut ranked: Vec<(&String, &u64)> = values.iter().collect();
    ranked.sort_by(|one, other| other.1.cmp(one.1).then(one.0.cmp(other.0)));
    let kind = kinds.get(&name).map_or("text", String::as_str);
    let common = ranked.into_iter().take(COMMON).map(|(value, _)| value.clone()).collect();
    Field { name, kind: kind.to_owned(), common, values: u64::try_from(values.len()).unwrap_or(u64::MAX) }
}

pub fn holds(io: Io<'_>, snapshot: &Snapshot, key: &str) -> Result<bool, Failure> {
    let _ = io;
    let name = folded(key.trim());
    for part in snapshot.parts() {
        if part.opened.rows.columns().holds(&name) == Some(true) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[must_use]
pub fn chosen(held: Vec<FieldValue>, names: &[String]) -> Vec<FieldValue> {
    let wanted: Vec<String> = names.iter().map(|name| folded(name.trim())).collect();
    held.into_iter().filter(|field| wanted.contains(&folded(field.name.trim()))).collect()
}

pub(crate) fn unknown(scopes: &[Scope], names: &[String], deadline: Deadline) -> Result<Option<String>, Refusal> {
    if names.is_empty() {
        return Ok(None);
    }
    let known = known_names(scopes, deadline)?;
    let held: Vec<String> = known.iter().map(|name| folded(name.trim())).collect();
    let mut missing: Vec<String> =
        names.iter().map(|name| folded(name.trim())).filter(|name| !held.contains(name)).collect();
    missing.sort_unstable();
    missing.dedup();
    if missing.is_empty() {
        return Ok(None);
    }
    let what = match missing.as_slice() {
        [one] => format!("the field `{one}`"),
        many => format!("the fields {}", quoted(many)),
    };
    Ok(Some(format!("no searched collection holds {what} the fields name; they hold: {}", shown(&known))))
}

pub(crate) fn known(scopes: &[Scope], deadline: Deadline) -> Result<String, Refusal> {
    let known = known_names(scopes, deadline)?;
    Ok(shown(&known))
}

fn shown(known: &[String]) -> String {
    if known.is_empty() { "none".to_owned() } else { known.join(", ") }
}

fn known_names(scopes: &[Scope], deadline: Deadline) -> Result<Vec<String>, Refusal> {
    let mut known = Vec::new();
    for scope in scopes {
        let held = fields(scope.collection.io(deadline), &scope.collection.snapshot())?;
        known.extend(held.into_iter().map(|field| field.name));
    }
    known.sort_unstable();
    known.dedup();
    Ok(known)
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
