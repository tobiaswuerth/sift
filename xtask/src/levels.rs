use std::collections::{BTreeMap, BTreeSet};

use syn::visit::{self, Visit};
use syn::{
    Ident, ItemConst, ItemEnum, ItemFn, ItemImpl, ItemMacro, ItemMod, ItemStatic, ItemStruct, ItemTrait, ItemType,
    ItemUnion, ItemUse, Macro, Path,
};

use crate::imports::{Imported, imports};
use crate::macros::walk;
use crate::syntax::{Parsed, line};

pub const THIN: &str = "a crate root holds only `mod` and `use` lines, a program's also its `fn main` and allocator: \
                        move this into a module";
pub const LATER: &str = "the `mod` lines run from the lowest module to the highest: declare it earlier, or move what \
                         is needed into a module declared before both";
pub const UNDECLARED: &str = "no `mod` line declares this module: declare it or remove the file";
const LIBRARY: &str = "lib.rs";
const PROGRAM: &str = "main.rs";
const ABOVE: &[&str] = &["crate", "self", "super"];
const SOURCE_FOLDER: &str = "/src/";
const SUITE_FOLDER: &str = "/tests/suite/";

struct RootItem {
    name: String,
    line: usize,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Role {
    #[default]
    Library,
    Program,
}

#[derive(Default)]
struct Module {
    file: String,
    role: Role,
    children: Vec<String>,
    files: Vec<String>,
    imported: Vec<Imported>,
    held: Vec<RootItem>,
    uses: Vec<Vec<String>>,
    above: BTreeMap<String, Vec<String>>,
}

struct Gatherer<'m> {
    module: &'m mut Module,
    depth: usize,
}

impl Gatherer<'_> {
    fn hold(&mut self, name: &str, at: usize) {
        if self.depth == 0 {
            self.module.held.push(RootItem { name: name.to_owned(), line: at });
        }
    }

    fn hold_ident(&mut self, ident: &Ident) {
        self.hold(&ident.to_string(), line(ident.span()));
    }
}

fn raise(used: &mut Vec<String>) {
    match used.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["super", "super", ..] => drop(used.remove(0)),
        ["super", ..] => used.splice(..1, ["self".to_owned()]).for_each(drop),
        _ => {}
    }
}

impl<'a> Visit<'a> for Gatherer<'_> {
    fn visit_item_mod(&mut self, item: &'a ItemMod) {
        if self.depth == 0 {
            self.module.children.push(item.ident.to_string());
            self.module.files.extend(item.content.is_none().then(|| item.ident.to_string()));
        }
        if item.content.is_some() {
            self.hold_ident(&item.ident);
        }
        self.depth = self.depth.saturating_add(1);
        let before = self.module.uses.len();
        visit::visit_item_mod(self, item);
        for used in self.module.uses.iter_mut().skip(before) {
            raise(used);
        }
        self.depth = self.depth.saturating_sub(1);
    }

    fn visit_item_use(&mut self, item: &'a ItemUse) {
        let mut found = imports(item);
        self.module.uses.extend(found.iter().map(|imported| imported.path.clone()));
        for imported in &found {
            if imported.path.iter().all(|segment| ABOVE.contains(&segment.as_str())) {
                self.module.above.insert(imported.alias.clone(), imported.path.clone());
            }
        }
        if self.depth == 0 {
            self.module.imported.append(&mut found);
        }
    }

    fn visit_item_fn(&mut self, item: &'a ItemFn) {
        if !(self.module.role == Role::Program && item.sig.ident == "main") {
            self.hold_ident(&item.sig.ident);
        }
        self.depth = self.depth.saturating_add(1);
        visit::visit_item_fn(self, item);
        self.depth = self.depth.saturating_sub(1);
    }

    fn visit_item_impl(&mut self, item: &'a ItemImpl) {
        self.hold("impl", line(item.impl_token.span));
        self.depth = self.depth.saturating_add(1);
        visit::visit_item_impl(self, item);
        self.depth = self.depth.saturating_sub(1);
    }

    fn visit_item_trait(&mut self, item: &'a ItemTrait) {
        self.hold_ident(&item.ident);
        self.depth = self.depth.saturating_add(1);
        visit::visit_item_trait(self, item);
        self.depth = self.depth.saturating_sub(1);
    }

    fn visit_item_struct(&mut self, item: &'a ItemStruct) {
        self.hold_ident(&item.ident);
        visit::visit_item_struct(self, item);
    }

    fn visit_item_enum(&mut self, item: &'a ItemEnum) {
        self.hold_ident(&item.ident);
        visit::visit_item_enum(self, item);
    }

    fn visit_item_union(&mut self, item: &'a ItemUnion) {
        self.hold_ident(&item.ident);
        visit::visit_item_union(self, item);
    }

    fn visit_item_type(&mut self, item: &'a ItemType) {
        self.hold_ident(&item.ident);
        visit::visit_item_type(self, item);
    }

    fn visit_item_const(&mut self, item: &'a ItemConst) {
        self.hold_ident(&item.ident);
        visit::visit_item_const(self, item);
    }

    fn visit_item_static(&mut self, item: &'a ItemStatic) {
        let allocator = item.attrs.iter().any(|attribute| attribute.path().is_ident("global_allocator"));
        if !(self.module.role == Role::Program && allocator) {
            self.hold_ident(&item.ident);
        }
        visit::visit_item_static(self, item);
    }

    fn visit_item_macro(&mut self, item: &'a ItemMacro) {
        self.hold("macro", line(item.mac.bang_token.span));
        visit::visit_item_macro(self, item);
    }

    fn visit_macro(&mut self, called: &'a Macro) {
        walk(self, called);
        visit::visit_macro(self, called);
    }

    fn visit_path(&mut self, path: &'a Path) {
        if path.segments.len() > 1 {
            self.module.uses.push(path.segments.iter().map(|segment| segment.ident.to_string()).collect());
        }
        visit::visit_path(self, path);
    }
}

struct Located<'a> {
    package: &'a str,
    inner: Vec<String>,
}

fn located<'a>(path: &'a str, below: &str) -> Option<Located<'a>> {
    let (package, inner) = path.split_once(below)?;
    let mut parts: Vec<String> = inner.trim_end_matches(".rs").split('/').map(str::to_owned).collect();
    if parts.last().is_some_and(|last| last == "mod") {
        parts.pop();
    }
    Some(Located { package, inner: parts })
}

type Tree = BTreeMap<Vec<String>, Module>;

fn read(tree: &Parsed<'_>, role: Role) -> Module {
    let mut module = Module { file: tree.source.path.clone(), role, ..Module::default() };
    let mut reader = Gatherer { module: &mut module, depth: 0 };
    reader.visit_file(&tree.file);
    for used in &mut module.uses {
        if let Some(meant) = used.first().and_then(|head| module.above.get(head)) {
            used.splice(..1, meant.iter().cloned());
        }
        if used.first().is_some_and(|head| head == "self") && used.get(1).is_some_and(|next| next == "super") {
            used.remove(0);
        }
    }
    module
}

fn roots(code: &[&Parsed<'_>]) -> BTreeMap<String, Tree> {
    let mut crates: BTreeMap<String, Tree> = BTreeMap::new();
    for tree in code {
        let Some(placed) = located(&tree.source.path, SOURCE_FOLDER) else { continue };
        let [root] = placed.inner.as_slice() else { continue };
        let role = if format!("{root}.rs") == PROGRAM { Role::Program } else { Role::Library };
        if role == Role::Program || format!("{root}.rs") == LIBRARY {
            let key = format!("{}/src/{root}.rs", placed.package);
            crates.entry(key).or_default().insert(Vec::new(), read(tree, role));
        }
    }
    crates
}

fn home(crates: &BTreeMap<String, Tree>, package: &str, top: &str) -> String {
    let program = format!("{package}/src/{PROGRAM}");
    let library = format!("{package}/src/{LIBRARY}");
    let declared = crates
        .get(&program)
        .and_then(|tree| tree.get(&Vec::new()))
        .is_some_and(|root| root.children.iter().any(|child| child == top));
    if declared || (!crates.contains_key(&library) && crates.contains_key(&program)) { program } else { library }
}

fn tree(code: &[&Parsed<'_>]) -> BTreeMap<String, Tree> {
    let mut crates = roots(code);
    for tree in code {
        let Some(placed) = located(&tree.source.path, SOURCE_FOLDER) else { continue };
        let Some(top) = placed.inner.first() else { continue };
        if placed.inner.len() == 1 && [LIBRARY, PROGRAM].contains(&format!("{top}.rs").as_str()) {
            continue;
        }
        let key = home(&crates, placed.package, top);
        crates.entry(key).or_default().insert(placed.inner.clone(), read(tree, Role::Library));
    }
    crates
}

fn absolute(path: &[String], here: &[String], tree: &Tree) -> Option<Vec<String>> {
    let (first, rest) = path.split_first()?;
    let children = tree.get(here).map_or(&[][..], |module| module.children.as_slice());
    match first.as_str() {
        "crate" => Some(rest.to_vec()),
        "self" => Some(here.iter().chain(rest).cloned().collect()),
        "super" => {
            let ups = path.iter().take_while(|segment| *segment == "super").count();
            let base = here.get(..here.len().checked_sub(ups)?)?;
            Some(base.iter().chain(path.iter().skip(ups)).cloned().collect())
        }
        named if children.iter().any(|child| child == named) => Some(here.iter().chain(path).cloned().collect()),
        _ => None,
    }
}

fn exports(tree: &Tree, at: &[String]) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    let Some(module) = tree.get(at) else { return found };
    for imported in module.imported.iter().filter(|imported| !imported.alias.is_empty()) {
        let Some(target) = absolute(&imported.path, at, tree) else { continue };
        let Some([child, ..]) = target.strip_prefix(at) else { continue };
        if module.children.contains(child) {
            found.insert(imported.alias.clone(), child.clone());
        }
    }
    found
}

fn resolved(target: &[String], tree: &Tree) -> Vec<String> {
    let mut at: Vec<String> = Vec::new();
    for segment in target {
        let Some(module) = tree.get(&at) else { break };
        if module.children.contains(segment) {
            at.push(segment.clone());
        } else {
            at.extend(exports(tree, &at).remove(segment));
            break;
        }
    }
    at
}

fn ordered(tree: &Tree, from: &[String], to: &[String]) -> Option<String> {
    let shared = from.iter().zip(to).take_while(|(one, other)| one == other).count();
    let (user, wanted) = (from.get(shared)?, to.get(shared)?);
    let parent = tree.get(from.get(..shared)?)?;
    let place = |name: &String| parent.children.iter().position(|child| child == name);
    let later = place(wanted)? > place(user)?;
    later.then(|| format!("{}: {user} uses {wanted}, which is declared after it: {LATER}", parent.file))
}

fn declared(tree: &Tree, path: &[String]) -> bool {
    let Some((name, above)) = path.split_last() else { return true };
    tree.get(above).is_some_and(|owner| owner.files.contains(name))
}

fn suite_faults(parsed: &[Parsed<'_>]) -> Vec<String> {
    let mut suites: BTreeMap<&str, Tree> = BTreeMap::new();
    for tree in parsed {
        let Some(placed) = located(&tree.source.path, SUITE_FOLDER) else { continue };
        let inner = if format!("{}.rs", placed.inner.join("/")) == PROGRAM { Vec::new() } else { placed.inner };
        suites.entry(placed.package).or_default().insert(inner, read(tree, Role::Program));
    }
    let mut found = Vec::new();
    for suite in suites.values() {
        let undeclared = suite.iter().filter(|(path, _)| !declared(suite, path));
        found.extend(undeclared.map(|(_, module)| format!("{}: {UNDECLARED}", module.file)));
    }
    found
}

fn tree_faults(key: &str, tree: &Tree) -> Vec<String> {
    let mut found = Vec::new();
    if let Some(root) = tree.get(&Vec::new()) {
        found.extend(root.held.iter().map(|item| format!("{key}:{}: {}: {THIN}", item.line, item.name)));
    }
    let mut later = BTreeSet::new();
    for (path, module) in tree.iter().filter(|(path, _)| !path.is_empty()) {
        if !declared(tree, path) {
            found.push(format!("{}: {UNDECLARED}", module.file));
        }
        for used in &module.uses {
            let target = absolute(used, path, tree).map(|target| resolved(&target, tree));
            later.extend(target.and_then(|target| ordered(tree, path, &target)));
        }
    }
    found.extend(later);
    found
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>]) -> Vec<String> {
    let code: Vec<&Parsed<'_>> = parsed.iter().filter(|tree| !tree.source.test()).collect();
    let mut found: Vec<String> = tree(&code).iter().flat_map(|(key, tree)| tree_faults(key, tree)).collect();
    found.extend(suite_faults(parsed));
    found
}
