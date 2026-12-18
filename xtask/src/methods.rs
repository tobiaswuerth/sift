use std::collections::BTreeMap;

use crate::syntax::{Function, Parsed, functions};

pub const MOST_METHODS: usize = 10;

#[must_use]
pub fn faults(parsed: &[Parsed<'_>]) -> Vec<String> {
    let mut counts: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for tree in parsed {
        let owners = counts.entry(tree.source.package()).or_default();
        for function in functions(tree).iter().filter(|function| Function::method(function)) {
            let count = owners.entry(function.owner.clone()).or_default();
            *count = usize::saturating_add(*count, 1);
        }
    }
    let mut found = Vec::new();
    for (package, owners) in counts {
        for (owner, methods) in owners.into_iter().filter(|(_, methods)| *methods > MOST_METHODS) {
            found.push(format!("{package}: {owner} has {methods} methods, the most is {MOST_METHODS}: split it"));
        }
    }
    found
}
