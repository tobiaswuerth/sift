use std::collections::{BTreeMap, BTreeSet};

use syn::ItemTrait;
use syn::visit::{self, Visit};

use crate::syntax::{Function, Parsed, functions};

pub const MOST_METHODS: usize = 10;

#[derive(Default)]
struct Traits {
    named: BTreeSet<String>,
}

impl<'a> Visit<'a> for Traits {
    fn visit_item_trait(&mut self, item: &'a ItemTrait) {
        self.named.insert(item.ident.to_string());
        visit::visit_item_trait(self, item);
    }
}

fn traits(parsed: &[Parsed<'_>]) -> BTreeSet<String> {
    let mut traits = Traits::default();
    for tree in parsed {
        traits.visit_file(&tree.file);
    }
    traits.named
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>]) -> Vec<String> {
    let local = traits(parsed);
    let counted =
        |function: &&Function<'_>| function.method() || (function.given && local.contains(&function.implemented));
    let mut counts: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for tree in parsed {
        let owners = counts.entry(tree.source.package()).or_default();
        for function in functions(tree).iter().filter(counted) {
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
