use syn::visit::{self, Visit};
use syn::{Expr, ExprCall, Macro};

use crate::allowed::Allowed;
use crate::catalog::{Catalog, OWNED_SLICE, product};
use crate::imports::{Renames, Resolver};
use crate::macros::walk;
use crate::paths::path_line;
use crate::syntax::{Parsed, functions, loose};

pub const UNBOUNDED_CHANNEL: &str = "a channel without a capacity: use a channel with a capacity, such as \
                                     sync_channel(CONST), and give the constant its bound in a test";
pub const UNBOUNDED_FIELD: &str = "a collection field of a long-lived type without a bound: compare the field itself, \
                                   in this file, with a constant of the crate that a test asserts as its bound, or cut \
                                   it to one with `truncate` or `drain`, or the reviewer lists the place with its \
                                   reason in xtask/src/unbounded.rs, for the worker protocol in \
                                   xtask/src/unbounded_talks.rs, for the planner, the models, the worker, the links \
                                   and the agent in xtask/src/unbounded_models.rs, for sync in \
                                   xtask/src/unbounded_sync.rs, for what stands above it in \
                                   xtask/src/unbounded_above.rs, or in xtask/src/sized.rs where it grows with the \
                                   input by design";
pub const UNNEEDED_BOUND: &str = "is listed as a bound in xtask/src/unbounded.rs or one of the lists beside it and \
                                  nothing there needs it: remove the entry";
const COLLECTIONS: &[&str] =
    &["Vec", "VecDeque", "HashMap", "BTreeMap", "HashSet", "BTreeSet", "BinaryHeap", "LinkedList", OWNED_SLICE];
struct Caught {
    line: usize,
    kind: String,
}

struct Channels<'r> {
    resolver: &'r Resolver<'r>,
    found: Vec<Caught>,
}

impl<'a> Visit<'a> for Channels<'_> {
    fn visit_expr_call(&mut self, call: &'a ExprCall) {
        if let Expr::Path(named) = call.func.as_ref() {
            let empty = call.args.is_empty();
            let resolved = self.resolver.resolved(&named.path);
            let mut lasts = resolved.iter().filter_map(|path| path.rsplit("::").next());
            if let Some(last) = lasts.find(|last| *last == "unbounded_channel" || (*last == "channel" && empty)) {
                self.found.push(Caught { line: path_line(&named.path), kind: last.to_owned() });
            }
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_macro(&mut self, called: &'a Macro) {
        walk(self, called);
    }
}

fn allowed_out(allowed: &[Allowed], needed: &mut [bool], place: &str, kind: &str) -> bool {
    let Some(index) = allowed.iter().position(|entry| entry.place == place && entry.kind == kind) else {
        return false;
    };
    let _marked = needed.get_mut(index).map(|slot| *slot = true);
    true
}

fn channel_faults(tree: &Parsed<'_>, resolver: &Resolver<'_>, allowed: &[Allowed], needed: &mut [bool]) -> Vec<String> {
    let path = tree.source.path.as_str();
    let mut found = Vec::new();
    let mut judge = |titled: &str, visit: &dyn Fn(&mut Channels<'_>)| {
        let mut channels = Channels { resolver, found: Vec::new() };
        visit(&mut channels);
        for Caught { line, kind } in channels.found {
            if !allowed_out(allowed, needed, &format!("{path} {titled}"), &kind) {
                found.push(format!("{path}:{line}: {titled}: {kind}: {UNBOUNDED_CHANNEL}"));
            }
        }
    };
    for function in functions(tree) {
        judge(&function.titled(), &|channels| function.block.into_iter().for_each(|block| channels.visit_block(block)));
    }
    for held in loose(tree) {
        judge(&held.name, &|channels| channels.visit_expr(held.value));
    }
    found
}

fn field_faults(catalog: &Catalog, allowed: &[Allowed], needed: &mut [bool]) -> Vec<String> {
    let mut found = Vec::new();
    for shape in catalog.lasting() {
        let place = format!("{} {}", shape.path, shape.name);
        for field in &shape.fields {
            let collection = catalog.referenced(&field.kind).iter().any(|name| COLLECTIONS.contains(&name.as_str()));
            let unbounded = collection && !catalog.bounded(&shape.path, &shape.name, &field.name);
            if unbounded && !allowed_out(allowed, needed, &place, &field.name) {
                found.push(format!("{}:{}: {}.{}: {UNBOUNDED_FIELD}", shape.path, field.line, shape.name, field.name));
            }
        }
    }
    found
}

fn idle(parsed: &[Parsed<'_>], allowed: &[Allowed], needed: &[bool]) -> Vec<String> {
    let present = |place: &str| {
        let file = place.split_once(' ').map_or(place, |(file, _)| file);
        parsed.iter().any(|tree| tree.source.path == file)
    };
    allowed
        .iter()
        .zip(needed)
        .filter(|(entry, needed)| !**needed && present(entry.place))
        .map(|(entry, _)| format!("{} {} {UNNEEDED_BOUND}", entry.place, entry.kind))
        .collect()
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>], allowed: &[Allowed]) -> Vec<String> {
    let catalog = Catalog::of(parsed);
    let renames = Renames::of(parsed);
    let mut needed = vec![false; allowed.len()];
    let mut found = Vec::new();
    for tree in product(parsed) {
        let resolver = Resolver::of(tree, &renames);
        found.extend(channel_faults(tree, &resolver, allowed, &mut needed));
    }
    found.extend(field_faults(&catalog, allowed, &mut needed));
    found.extend(idle(parsed, allowed, &needed));
    found
}
