use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

use syn::visit::{self, Visit};
use syn::{
    Attribute, Fields, GenericParam, Generics, Ident, ImplItem, ImplItemConst, ImplItemFn, ItemConst, ItemEnum, ItemFn,
    ItemImpl, ItemMod, ItemStatic, ItemStruct, ItemTrait, ItemType, ItemUse, Path as Named, TraitItem, Type,
    Visibility,
};

use crate::files::relative;
use crate::syntax::{Parsed, tokens};

pub const CHANGED: &str = "the public interface changed: the reviewer records it with `cargo xtask api`";
pub const LEFT_BEHIND: &str = "records the interface of a crate that is gone or has none: the reviewer records anew with \
                         `cargo xtask api`, which removes it";
pub const UNRECORDED: &str = "has no recorded public interface: the reviewer records it with `cargo xtask api`";
const RECORDS: &str = "proof/api";
const PROMISES: &[&str] = &["derive", "non_exhaustive", "repr", "serde"];

struct Public<'h> {
    module: String,
    owner: Option<String>,
    hidden: &'h BTreeSet<String>,
    found: BTreeSet<String>,
}

const fn public(visibility: &Visibility) -> bool {
    matches!(visibility, Visibility::Public(_))
}

fn shaped(kind: &str, parts: &[String]) -> String {
    let shown: Vec<&str> =
        std::iter::once(kind).chain(parts.iter().map(String::as_str).filter(|part| !part.is_empty())).collect();
    shown.join(" ")
}

fn titled(path: &Named) -> String {
    path.segments.last().map_or_else(String::new, |last| last.ident.to_string())
}

fn bounded(generics: &Generics) -> bool {
    let bound = |one: &GenericParam| matches!(one, GenericParam::Type(kind) if !kind.bounds.is_empty());
    generics.where_clause.is_some() || generics.params.iter().any(bound)
}

impl Public<'_> {
    fn note(&mut self, visibility: &Visibility, name: &str, shape: &str) {
        if public(visibility) {
            self.found.insert(format!("{}::{name} {shape}", self.module));
        }
    }

    fn note_promises(&mut self, name: &str, attributes: &[Attribute]) {
        for one in attributes.iter().filter(|one| PROMISES.iter().any(|kept| one.path().is_ident(kept))) {
            self.found.insert(format!("{}::{name} {}", self.module, tokens(one)));
        }
    }

    fn note_fields(&mut self, name: &str, fields: &Fields) {
        for (place, field) in fields.iter().enumerate() {
            let field_name = field.ident.as_ref().map_or_else(|| place.to_string(), ToString::to_string);
            self.note(&field.vis, &format!("{name}.{field_name}"), &format!("field {}", tokens(&field.ty)));
            self.note_promises(&format!("{name}.{field_name}"), &field.attrs);
        }
    }

    fn note_implementation(&mut self, item: &ItemImpl, promise: &Named) {
        let owner = if let Type::Path(named) = item.self_ty.as_ref() { titled(&named.path) } else { String::new() };
        if self.hidden.contains(&owner) || self.hidden.contains(&titled(promise)) {
            return;
        }
        let held = item.items.iter().filter(|held| !matches!(held, ImplItem::Fn(_))).map(tokens);
        let shape = format!("{} for {}", tokens(promise), tokens(&item.self_ty));
        let parts = [tokens(&item.generics), shape, tokens(&item.generics.where_clause)];
        let parts: Vec<String> = parts.into_iter().chain(held).collect();
        self.found.insert(format!("{} {}", self.module, shaped("impl", &parts)));
    }

    fn note_trait_items(&mut self, name: &str, items: &[TraitItem]) {
        for item in items {
            let shape = match item {
                TraitItem::Fn(function) => format!("{} {}", function.sig.ident, tokens(&function.sig)),
                TraitItem::Const(constant) => format!("{} const {}", constant.ident, tokens(&constant.ty)),
                TraitItem::Type(kind) => format!("{} type {}", kind.ident, tokens(&kind.bounds)),
                TraitItem::Macro(_) | TraitItem::Verbatim(_) | _ => format!("item {}", tokens(item)),
            };
            self.found.insert(format!("{}::{name}::{shape}", self.module));
            if let TraitItem::Fn(function) = item
                && function.default.is_some()
            {
                self.found.insert(format!("{}::{name}::{} default", self.module, function.sig.ident));
            }
        }
    }
}

impl<'a> Visit<'a> for Public<'_> {
    fn visit_item_fn(&mut self, item: &'a ItemFn) {
        self.note(&item.vis, &item.sig.ident.to_string(), &tokens(&item.sig));
    }

    fn visit_item_struct(&mut self, item: &'a ItemStruct) {
        let name = item.ident.to_string();
        if public(&item.vis) {
            let parts = [tokens(&item.generics), tokens(&item.generics.where_clause)];
            self.note(&item.vis, &name, &shaped("struct", &parts));
            self.note_promises(&name, &item.attrs);
            self.note_fields(&name, &item.fields);
        }
    }

    fn visit_item_enum(&mut self, item: &'a ItemEnum) {
        let variants: Vec<String> = item.variants.iter().map(tokens).collect();
        let listed = format!("{{{}}}", variants.join(", "));
        let shape = shaped("enum", &[tokens(&item.generics), tokens(&item.generics.where_clause), listed]);
        if public(&item.vis) {
            self.note(&item.vis, &item.ident.to_string(), &shape);
            self.note_promises(&item.ident.to_string(), &item.attrs);
        }
    }

    fn visit_item_trait(&mut self, item: &'a ItemTrait) {
        let name = item.ident.to_string();
        if public(&item.vis) {
            let bounds =
                if item.supertraits.is_empty() { String::new() } else { format!(": {}", tokens(&item.supertraits)) };
            let shape = shaped("trait", &[tokens(&item.generics), bounds, tokens(&item.generics.where_clause)]);
            self.note(&item.vis, &name, &shape);
            self.note_trait_items(&name, &item.items);
        }
    }

    fn visit_item_type(&mut self, item: &'a ItemType) {
        let value = format!("= {}", tokens(&item.ty));
        let shape = shaped("type", &[tokens(&item.generics), tokens(&item.generics.where_clause), value]);
        self.note(&item.vis, &item.ident.to_string(), &shape);
    }

    fn visit_item_const(&mut self, item: &'a ItemConst) {
        self.note(&item.vis, &item.ident.to_string(), &format!("const {}", tokens(&item.ty)));
    }

    fn visit_item_static(&mut self, item: &'a ItemStatic) {
        self.note(&item.vis, &item.ident.to_string(), &format!("static {}", tokens(&item.ty)));
    }

    fn visit_item_mod(&mut self, item: &'a ItemMod) {
        self.note(&item.vis, &item.ident.to_string(), "mod");
        if public(&item.vis) && item.content.is_some() {
            let within = format!("{}::{}", self.module, item.ident);
            let outer = std::mem::replace(&mut self.module, within);
            visit::visit_item_mod(self, item);
            self.module = outer;
        }
    }

    fn visit_item_use(&mut self, item: &'a ItemUse) {
        if public(&item.vis) {
            self.found.insert(format!("{} use {}", self.module, tokens(&item.tree)));
        }
    }

    fn visit_item_impl(&mut self, item: &'a ItemImpl) {
        if let Some(promise) = &item.trait_ {
            self.note_implementation(item, &promise.0);
            return;
        }
        let Type::Path(named) = item.self_ty.as_ref() else { return };
        let owner = titled(&named.path);
        self.owner = Some(owner.clone());
        let before = self.found.len();
        visit::visit_item_impl(self, item);
        self.owner = None;
        if self.found.len() > before && bounded(&item.generics) {
            let parts = [tokens(&item.generics), tokens(&item.generics.where_clause)];
            self.found.insert(format!("{}::{owner} {}", self.module, shaped("impl", &parts)));
        }
    }

    fn visit_impl_item_fn(&mut self, item: &'a ImplItemFn) {
        let owner = self.owner.clone().unwrap_or_default();
        self.note(&item.vis, &format!("{owner}::{}", item.sig.ident), &tokens(&item.sig));
    }

    fn visit_impl_item_const(&mut self, item: &'a ImplItemConst) {
        let owner = self.owner.clone().unwrap_or_default();
        self.note(&item.vis, &format!("{owner}::{}", item.ident), &format!("const {}", tokens(&item.ty)));
    }
}

#[derive(Default)]
struct Withheld {
    names: BTreeSet<String>,
}

impl Withheld {
    fn note(&mut self, visibility: &Visibility, name: &Ident) {
        if !public(visibility) {
            self.names.insert(name.to_string());
        }
    }
}

impl<'a> Visit<'a> for Withheld {
    fn visit_item_struct(&mut self, item: &'a ItemStruct) {
        self.note(&item.vis, &item.ident);
    }

    fn visit_item_enum(&mut self, item: &'a ItemEnum) {
        self.note(&item.vis, &item.ident);
    }

    fn visit_item_trait(&mut self, item: &'a ItemTrait) {
        self.note(&item.vis, &item.ident);
    }
}

fn module(inner: &str) -> String {
    let stem = inner.trim_end_matches(".rs").trim_end_matches("/mod");
    if stem == "lib" || stem == "main" { "crate".to_owned() } else { format!("crate::{}", stem.replace('/', "::")) }
}

#[must_use]
pub fn current(parsed: &[Parsed<'_>]) -> BTreeMap<String, BTreeSet<String>> {
    let held = |tree: &&Parsed<'_>| tree.source.path.starts_with("crates/") && !tree.source.test();
    let mut withheld: BTreeMap<String, Withheld> = BTreeMap::new();
    for tree in parsed.iter().filter(held) {
        withheld.entry(tree.source.package()).or_default().visit_file(&tree.file);
    }
    let mut packages: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for tree in parsed.iter().filter(held) {
        let Some((package, inner)) = tree.source.path.split_once("/src/") else { continue };
        let hidden = &withheld.entry(package.to_owned()).or_default().names;
        let mut public = Public { module: module(inner), owner: None, hidden, found: BTreeSet::new() };
        public.visit_file(&tree.file);
        packages.entry(package.to_owned()).or_default().append(&mut public.found);
    }
    packages
}

fn record_path(root: &Path, package: &str) -> std::path::PathBuf {
    root.join(RECORDS).join(format!("{}.txt", package.rsplit('/').next().unwrap_or(package)))
}

fn stale(root: &Path, packages: &BTreeMap<String, BTreeSet<String>>) -> io::Result<Vec<String>> {
    let folder = root.join(RECORDS);
    if !folder.exists() {
        return Ok(Vec::new());
    }
    let held: BTreeSet<_> = packages.keys().map(|package| relative(root, &record_path(root, package))).collect();
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        found.extend(Some(relative(root, &entry?.path())).filter(|path| !held.contains(path)));
    }
    found.sort();
    Ok(found)
}

#[must_use]
pub fn faults(root: &Path, parsed: &[Parsed<'_>]) -> Vec<String> {
    let packages = current(parsed);
    let mut found = match stale(root, &packages) {
        Ok(stale) => stale.into_iter().map(|path| format!("{path} {LEFT_BEHIND}")).collect(),
        Err(error) => vec![format!("{RECORDS} cannot be listed: {error}")],
    };
    for (package, names) in packages {
        let Ok(text) = fs::read_to_string(record_path(root, &package)) else {
            if !names.is_empty() {
                found.push(format!("{package} {UNRECORDED}"));
            }
            continue;
        };
        let recorded: BTreeSet<String> = text.lines().map(str::to_owned).collect();
        found.extend(names.difference(&recorded).map(|name| format!("{package}: + {name}: {CHANGED}")));
        found.extend(recorded.difference(&names).map(|name| format!("{package}: - {name}: {CHANGED}")));
    }
    found
}

pub fn record(root: &Path, parsed: &[Parsed<'_>]) -> io::Result<usize> {
    let packages = current(parsed);
    fs::create_dir_all(root.join(RECORDS))?;
    for gone in stale(root, &packages)? {
        fs::remove_file(root.join(gone))?;
    }
    for (package, names) in &packages {
        let lines: Vec<String> = names.iter().map(|name| format!("{name}\n")).collect();
        crate::files::replace(&record_path(root, package), lines.concat().as_bytes())?;
    }
    Ok(packages.len())
}
