use std::collections::{BTreeMap, BTreeSet};

use syn::visit::{self, Visit};
use syn::{ItemEnum, ItemStatic, ItemStruct, ItemType, ItemUse, TypePath};

use crate::allowed::Allowed;
use crate::bans;
use crate::imports::{Renames, imports};
use crate::owners::STDIO_OWNERS;
use crate::paths;
use crate::syntax::{Parsed, functions, line};

pub const PROCESS_STATIC: &str = "a static with interior mutability is process-wide state: open the value \
                                   at the program's edge and pass it down, or the reviewer lists the place \
                                   with its reason in xtask/src/allowed.rs";
pub const STDIO_BELOW_EDGE: &str = "standard output and error belong to the program's edge: pass the \
                                     streams in, or the reviewer lists the place with its reason in \
                                     xtask/src/allowed.rs";
pub const UNNEEDED_GLOBAL: &str = "is listed in xtask/src/allowed.rs and nothing there needs it: remove the entry";

const INTERIOR: &[&str] = &[
    "Mutex",
    "RwLock",
    "Once",
    "OnceLock",
    "OnceCell",
    "LazyLock",
    "LazyCell",
    "Cell",
    "RefCell",
    "UnsafeCell",
    "SyncUnsafeCell",
];
const ATOMIC: &str = "Atomic";

#[derive(Default)]
struct Interior {
    found: Vec<String>,
}

impl<'a> Visit<'a> for Interior {
    fn visit_type_path(&mut self, path: &'a TypePath) {
        self.found.extend(path.path.segments.iter().map(|segment| segment.ident.to_string()));
        visit::visit_type_path(self, path);
    }
}

fn named(visited: impl FnOnce(&mut Interior)) -> Vec<String> {
    let mut interior = Interior::default();
    visited(&mut interior);
    interior.found
}

#[derive(Default)]
struct Mutable {
    behind: BTreeMap<String, String>,
    grown: bool,
}

impl Mutable {
    fn of(parsed: &[Parsed<'_>]) -> Self {
        let mut mutable = Self { grown: true, ..Self::default() };
        while mutable.grown {
            mutable.grown = false;
            for tree in parsed {
                mutable.visit_file(&tree.file);
            }
        }
        mutable
    }

    fn kind(&self, names: &[String]) -> Option<String> {
        names.iter().find_map(|name| {
            let mutable = INTERIOR.contains(&name.as_str()) || name.starts_with(ATOMIC);
            if mutable { Some(name.clone()) } else { self.behind.get(name).cloned() }
        })
    }

    fn keep(&mut self, name: String, names: &[String]) {
        if let Some(kind) = self.kind(names).filter(|_| !self.behind.contains_key(&name)) {
            self.behind.insert(name, kind);
            self.grown = true;
        }
    }
}

impl<'a> Visit<'a> for Mutable {
    fn visit_item_struct(&mut self, item: &'a ItemStruct) {
        self.keep(item.ident.to_string(), &named(|interior| interior.visit_fields(&item.fields)));
    }

    fn visit_item_enum(&mut self, item: &'a ItemEnum) {
        self.keep(item.ident.to_string(), &named(|interior| interior.visit_item_enum(item)));
    }

    fn visit_item_type(&mut self, item: &'a ItemType) {
        self.keep(item.ident.to_string(), &named(|interior| interior.visit_type(&item.ty)));
    }

    fn visit_item_use(&mut self, item: &'a ItemUse) {
        for imported in imports(item).into_iter().filter(|imported| !imported.glob()) {
            self.keep(imported.alias, &imported.path);
        }
    }
}

struct StaticFound {
    name: String,
    line: usize,
    kind: String,
}

struct Statics<'m> {
    mutable: &'m Mutable,
    found: Vec<StaticFound>,
}

impl<'a> Visit<'a> for Statics<'_> {
    fn visit_item_static(&mut self, item: &'a ItemStatic) {
        if let Some(kind) = self.mutable.kind(&named(|interior| interior.visit_type(&item.ty))) {
            let found = StaticFound { name: item.ident.to_string(), line: line(item.ident.span()), kind };
            self.found.push(found);
        }
        visit::visit_item_static(self, item);
    }
}

struct Exemptions<'a> {
    allowed: &'a [Allowed],
    needed: BTreeSet<usize>,
}

impl<'a> Exemptions<'a> {
    const fn new(allowed: &'a [Allowed]) -> Self {
        Self { allowed, needed: BTreeSet::new() }
    }

    fn allows(&mut self, place: &str, kind: &str) -> bool {
        let Some(index) = self.allowed.iter().position(|entry| entry.place == place && entry.kind == kind) else {
            return false;
        };
        self.needed.insert(index);
        true
    }

    fn unneeded(&self, parsed: &[Parsed<'_>]) -> Vec<String> {
        let present = |place: &str| {
            let file = place.split_once(' ').map_or(place, |(file, _)| file);
            parsed.iter().any(|tree| tree.source.path == file)
        };
        let idle = self.allowed.iter().enumerate().filter(|(index, _)| !self.needed.contains(index));
        let kept = idle.filter(|(_, entry)| present(entry.place));
        kept.map(|(_, entry)| format!("{} {} {UNNEEDED_GLOBAL}", entry.place, entry.kind)).collect()
    }
}

fn static_faults(tree: &Parsed<'_>, mutable: &Mutable, exemptions: &mut Exemptions<'_>) -> Vec<String> {
    let mut statics = Statics { mutable, found: Vec::new() };
    statics.visit_file(&tree.file);
    let path = tree.source.path.as_str();
    let mut found = Vec::new();
    for item in statics.found {
        let place = format!("{path} {}", item.name);
        if exemptions.allows(&place, &item.kind) {
            continue;
        }
        let StaticFound { name, line, kind } = item;
        found.push(format!("{path}:{line}: {name}: {kind}: {PROCESS_STATIC}"));
    }
    found
}

fn stream(path: &str) -> Option<&'static str> {
    match path {
        "std::io::stderr" | "std::io::Stderr" => Some("stderr"),
        "std::io::stdout" | "std::io::Stdout" => Some("stdout"),
        _ => None,
    }
}

fn holder(tree: &Parsed<'_>, at: usize) -> Option<String> {
    let index = at.saturating_sub(1);
    let inside =
        functions(tree).into_iter().find(|function| function.lines().is_some_and(|range| range.contains(&index)));
    inside.map(|function| function.titled())
}

fn stdio_faults(tree: &Parsed<'_>, renames: &Renames, exemptions: &mut Exemptions<'_>) -> Vec<String> {
    let path = tree.source.path.as_str();
    if bans::owned(STDIO_OWNERS, path) {
        return Vec::new();
    }
    let mut found = Vec::new();
    for reference in paths::references(tree, renames) {
        let Some(kind) = stream(&reference.path) else { continue };
        let at = reference.line;
        let titled = holder(tree, at);
        let place = titled.as_ref().map_or_else(|| path.to_owned(), |titled| format!("{path} {titled}"));
        if exemptions.allows(&place, kind) {
            continue;
        }
        let subject = titled.map_or_else(|| kind.to_owned(), |titled| format!("{titled}: {kind}"));
        found.push(format!("{path}:{at}: {subject}: {STDIO_BELOW_EDGE}"));
    }
    found
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>], allowed: &[Allowed]) -> Vec<String> {
    let (renames, mutable) = (Renames::of(parsed), Mutable::of(parsed));
    let mut exemptions = Exemptions::new(allowed);
    let mut found = Vec::new();
    for tree in parsed.iter().filter(|tree| tree.source.path.starts_with("crates/")) {
        found.extend(static_faults(tree, &mutable, &mut exemptions));
        found.extend(stdio_faults(tree, &renames, &mut exemptions));
    }
    found.extend(exemptions.unneeded(parsed));
    found
}
