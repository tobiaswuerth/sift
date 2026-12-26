use std::collections::{BTreeMap, BTreeSet};

use syn::ItemTrait;
use syn::visit::{self, Visit};

use crate::imports::{Renames, Resolver};
use crate::syntax::{Parsed, functions};

pub const MOST_METHODS: usize = 10;
const WITHOUT_A_NAME: &str = "impl";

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

fn meant(resolver: &Resolver<'_>, name: &str) -> String {
    let paths = resolver.meant(&[name.to_owned()]);
    paths.first().and_then(|path| path.rsplit("::").next()).unwrap_or(name).to_owned()
}

fn parameter(owner: &str) -> bool {
    owner.chars().count() == 1
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>]) -> Vec<String> {
    let (local, renames) = (traits(parsed), Renames::of(parsed));
    let mut counts: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for tree in parsed {
        let place = if tree.source.test() { tree.source.path.clone() } else { tree.source.package() };
        let owners = counts.entry(place).or_default();
        let resolver = Resolver::of(tree, &renames);
        for function in functions(tree) {
            let dictated = function.given && !local.contains(&meant(&resolver, &function.implemented));
            if function.owner.is_empty() || function.owner == WITHOUT_A_NAME || dictated {
                continue;
            }
            let count = owners.entry(meant(&resolver, &function.owner)).or_default();
            *count = usize::saturating_add(*count, 1);
        }
    }
    let mut found = Vec::new();
    for (place, owners) in counts {
        let crowded = owners.into_iter().filter(|(owner, methods)| *methods > MOST_METHODS && !parameter(owner));
        found.extend(crowded.map(|(owner, methods)| {
            format!("{place}: {owner} has {methods} methods, the most is {MOST_METHODS}: split it")
        }));
    }
    found
}
