use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use sift_core::fields::FieldValue;
use sift_core::filter::Filter;
use sift_core::num::wide;
use sift_core::words::folded;
use sift_index::columns::{ColumnKind, Summary};
use sift_index::snapshot::Snapshot;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::living::{Removed, field_lives};

const COMMON: usize = 5;
pub const STILL_COUNTED: &str = "values of documents removed since the last merge may still be counted";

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
    pub note: Option<String>,
}

struct Surviving<'a> {
    summary: Summary<'a>,
    removed: Arc<Removed>,
}

impl Surviving<'_> {
    fn rows(&self, name: &str) -> u64 {
        u64::from(self.summary.held).saturating_sub(self.removed.passages(name, None))
    }
}

fn summed(name: &str, kept: &[Surviving<'_>]) -> HashMap<String, u64> {
    let mut sums: HashMap<String, u64> = HashMap::new();
    for part in kept {
        for counted in part.summary.listed {
            let left = counted.count.saturating_sub(part.removed.passages(name, Some(&counted.value)));
            if left > 0 {
                let sum = sums.entry(counted.value.clone()).or_default();
                *sum = sum.saturating_add(left);
            }
        }
    }
    sums
}

fn described(name: String, kept: &[Surviving<'_>]) -> Field {
    let sums = summed(&name, kept);
    let mut ranked: Vec<(&String, &u64)> = sums.iter().collect();
    ranked.sort_unstable_by(|one, other| other.1.cmp(one.1).then_with(|| one.0.cmp(other.0)));
    let common = ranked.into_iter().take(COMMON).map(|(value, _)| value.clone()).collect();
    let whole = kept.iter().all(|part| part.summary.distinct == wide(part.summary.listed.len()));
    let most = kept.iter().map(|part| part.summary.distinct).max().unwrap_or(0);
    let values = if whole { wide(sums.len()) } else { most };
    let kind = kept.iter().map(|part| part.summary.kind).reduce(ColumnKind::joined).map_or("", ColumnKind::name);
    Field { name, kind: kind.to_owned(), common, values }
}

pub fn fields(snapshot: &Snapshot, io: Io<'_>, most: usize) -> Result<FieldList, Failure> {
    let mut found: BTreeMap<String, Vec<Surviving<'_>>> = BTreeMap::new();
    for part in snapshot.parts() {
        let removed = Arc::new(Removed::from(io, part)?);
        let columns = part.opened.rows.columns();
        for name in columns.names() {
            let Some(summary) = columns.summary(&name) else { continue };
            let kept = Surviving { summary, removed: Arc::clone(&removed) };
            if field_lives(io, part, &name)? {
                found.entry(name).or_default().push(kept);
            }
        }
    }
    let untallied = found.values().flatten().any(|part| !part.removed.tallied());
    let more = wide(found.len().saturating_sub(most));
    let mut listed: Vec<(String, Vec<Surviving<'_>>)> = found.into_iter().collect();
    if more > 0 {
        let passages = |name: &str, kept: &[Surviving<'_>]| {
            kept.iter().fold(0_u64, |sum, part| sum.saturating_add(part.rows(name)))
        };
        listed.sort_by_cached_key(|(name, kept)| Reverse(passages(name, kept)));
        listed.truncate(most);
    }
    Ok(FieldList {
        fields: listed.into_iter().map(|(name, kept)| described(name, &kept)).collect(),
        more,
        note: untallied.then(|| STILL_COUNTED.to_owned()),
    })
}

pub fn holds(snapshot: &Snapshot, io: Io<'_>, key: &str) -> Result<bool, Failure> {
    let name = folded(key.trim());
    for part in snapshot.parts() {
        if field_lives(io, part, &name)? {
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
