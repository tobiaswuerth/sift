use std::collections::{BTreeMap, BTreeSet};

use syn::visit::{self, Visit};
use syn::{
    File, ItemConst, ItemEnum, ItemFn, ItemImpl, ItemMod, ItemStatic, ItemStruct, ItemTrait, ItemType, ItemUnion,
    ItemUse, Path, UseTree,
};

use crate::syntax::Parsed;

const ROOTS: &[&str] = &["lib.rs", "main.rs"];
const LIBRARY: &str = "lib";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Root,
    Module,
}

struct Uses {
    place: Place,
    found: BTreeSet<String>,
}

impl Uses {
    fn outside(&mut self, tree: &UseTree) {
        match tree {
            UseTree::Path(path) if path.ident == "crate" => self.inside(&path.tree),
            UseTree::Group(group) => group.items.iter().for_each(|item| self.outside(item)),
            UseTree::Path(_) | UseTree::Name(_) | UseTree::Rename(_) | UseTree::Glob(_) => {}
        }
    }

    fn inside(&mut self, tree: &UseTree) {
        match tree {
            UseTree::Path(path) if path.ident == "crate" => self.inside(&path.tree),
            UseTree::Path(path) => drop(self.found.insert(path.ident.to_string())),
            UseTree::Name(name) => drop(self.found.insert(name.ident.to_string())),
            UseTree::Rename(renamed) => drop(self.found.insert(renamed.ident.to_string())),
            UseTree::Group(group) => group.items.iter().for_each(|item| self.inside(item)),
            UseTree::Glob(_) => {}
        }
    }
}

impl<'a> Visit<'a> for Uses {
    fn visit_item_use(&mut self, item: &'a ItemUse) {
        if self.place == Place::Root { self.inside(&item.tree) } else { self.outside(&item.tree) }
    }

    fn visit_path(&mut self, path: &'a Path) {
        let mut names = path.segments.iter().map(|segment| segment.ident.to_string());
        if let (Some(first), Some(second)) = (names.next(), names.next()) {
            if first == "crate" {
                self.found.insert(second);
            } else if self.place == Place::Root {
                self.found.insert(first);
            }
        }
        visit::visit_path(self, path);
    }
}

#[derive(Default)]
struct Root {
    declared: BTreeSet<String>,
    defined: BTreeSet<String>,
    exported: BTreeMap<String, String>,
}

fn exports(tree: &UseTree, module: Option<&str>, into: &mut BTreeMap<String, String>) {
    match tree {
        UseTree::Path(path) if module.is_none() && path.ident == "crate" => exports(&path.tree, None, into),
        UseTree::Path(path) => {
            let named = path.ident.to_string();
            exports(&path.tree, Some(module.unwrap_or(&named)), into);
        }
        UseTree::Name(name) => {
            if let Some(module) = module {
                into.insert(name.ident.to_string(), module.to_owned());
            }
        }
        UseTree::Rename(renamed) => {
            if let Some(module) = module {
                into.insert(renamed.rename.to_string(), module.to_owned());
            }
        }
        UseTree::Group(group) => group.items.iter().for_each(|item| exports(item, module, into)),
        UseTree::Glob(_) => {}
    }
}

impl<'a> Visit<'a> for Root {
    fn visit_item_mod(&mut self, item: &'a ItemMod) {
        self.declared.insert(item.ident.to_string());
    }

    fn visit_item_use(&mut self, item: &'a ItemUse) {
        exports(&item.tree, None, &mut self.exported);
    }

    fn visit_item_impl(&mut self, _block: &'a ItemImpl) {}

    fn visit_item_fn(&mut self, item: &'a ItemFn) {
        self.defined.insert(item.sig.ident.to_string());
    }

    fn visit_item_struct(&mut self, item: &'a ItemStruct) {
        self.defined.insert(item.ident.to_string());
    }

    fn visit_item_enum(&mut self, item: &'a ItemEnum) {
        self.defined.insert(item.ident.to_string());
    }

    fn visit_item_union(&mut self, item: &'a ItemUnion) {
        self.defined.insert(item.ident.to_string());
    }

    fn visit_item_trait(&mut self, item: &'a ItemTrait) {
        self.defined.insert(item.ident.to_string());
    }

    fn visit_item_type(&mut self, item: &'a ItemType) {
        self.defined.insert(item.ident.to_string());
    }

    fn visit_item_const(&mut self, item: &'a ItemConst) {
        self.defined.insert(item.ident.to_string());
    }

    fn visit_item_static(&mut self, item: &'a ItemStatic) {
        self.defined.insert(item.ident.to_string());
    }
}

#[derive(Default)]
struct Crate {
    root: String,
    known: Root,
    nodes: BTreeMap<String, BTreeSet<String>>,
}

impl Crate {
    fn resolved(&self, from: &str, name: &str) -> Option<String> {
        let node = |candidate: &str| {
            (candidate != self.root && self.nodes.contains_key(candidate)).then(|| candidate.to_owned())
        };
        if from == self.root {
            return node(name);
        }
        let exported = self.known.exported.get(name).and_then(|module| node(module));
        let defined = self.known.defined.contains(name).then(|| self.root.clone());
        node(name).or(exported).or(defined).filter(|target| target != from)
    }

    fn graph(&self) -> Graph {
        let edges = |(from, names): (&String, &BTreeSet<String>)| {
            (from.clone(), names.iter().filter_map(|name| self.resolved(from, name)).collect())
        };
        self.nodes.iter().map(edges).collect()
    }
}

fn used(file: &File, place: Place) -> BTreeSet<String> {
    let mut uses = Uses { place, found: BTreeSet::new() };
    uses.visit_file(file);
    uses.found
}

struct Placed<'a> {
    package: &'a str,
    inner: &'a str,
}

fn split(path: &str) -> Option<Placed<'_>> {
    path.split_once("/src/").map(|(package, inner)| Placed { package, inner })
}

fn crates(code: &[&Parsed<'_>]) -> BTreeMap<String, Crate> {
    let mut found: BTreeMap<String, Crate> = BTreeMap::new();
    for tree in code {
        let Some(Placed { package, inner }) = split(&tree.source.path) else { continue };
        if !ROOTS.contains(&inner) {
            continue;
        }
        let mut known = Root::default();
        known.visit_file(&tree.file);
        let root = inner.trim_end_matches(".rs").to_owned();
        let nodes = BTreeMap::from([(root.clone(), used(&tree.file, Place::Root))]);
        found.insert(format!("{package}/src/{inner}"), Crate { root, known, nodes });
    }
    found
}

fn owner<'a>(crates: &'a mut BTreeMap<String, Crate>, package: &str, module: &str) -> &'a mut Crate {
    let program = format!("{package}/src/main.rs");
    let library = format!("{package}/src/lib.rs");
    let declared = crates.get(&program).is_some_and(|program| program.known.declared.contains(module));
    let only_program = !crates.contains_key(&library) && crates.contains_key(&program);
    let key = if declared || only_program { program } else { library };
    crates.entry(key).or_insert_with(|| Crate {
        root: LIBRARY.to_owned(),
        known: Root::default(),
        nodes: BTreeMap::from([(LIBRARY.to_owned(), BTreeSet::new())]),
    })
}

type Graph = BTreeMap<String, BTreeSet<String>>;

fn reached(graph: &Graph, from: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut open = vec![from.to_owned()];
    while let Some(at) = open.pop() {
        for next in graph.get(&at).into_iter().flatten() {
            if seen.insert(next.clone()) {
                open.push(next.clone());
            }
        }
    }
    seen
}

fn rings(graph: &Graph) -> BTreeSet<Vec<String>> {
    let reach: BTreeMap<&String, BTreeSet<String>> = graph.keys().map(|name| (name, reached(graph, name))).collect();
    let mut found = BTreeSet::new();
    for (name, forward) in &reach {
        let back = |other: &&String| reach.get(*other).is_some_and(|reached| reached.contains(*name));
        let ring: Vec<String> = forward.iter().filter(back).cloned().collect();
        if ring.len() > 1 {
            found.insert(ring);
        }
    }
    found
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>]) -> Vec<String> {
    let code: Vec<&Parsed<'_>> = parsed.iter().filter(|tree| !tree.source.test()).collect();
    let mut crates = crates(&code);
    for tree in &code {
        let Some(Placed { package, inner }) = split(&tree.source.path) else { continue };
        let top = inner.split('/').next().unwrap_or(inner);
        let module = top.strip_suffix(".rs").unwrap_or(top);
        if ROOTS.contains(&inner) {
            continue;
        }
        let mut needs = used(&tree.file, Place::Module);
        owner(&mut crates, package, module).nodes.entry(module.to_owned()).or_default().append(&mut needs);
    }
    let mut found = Vec::new();
    for (root, held) in crates {
        for ring in rings(&held.graph()) {
            let named = ring.join(", ");
            found.push(format!("{root}: the modules {named} need each other in a ring: let them depend one way"));
        }
    }
    found
}
