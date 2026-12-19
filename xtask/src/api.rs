use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

use syn::visit::{self, Visit};
use syn::{
    Fields, ImplItemConst, ImplItemFn, ItemConst, ItemEnum, ItemFn, ItemImpl, ItemMod, ItemStatic, ItemStruct,
    ItemTrait, ItemType, ItemUse, TraitItem, Type, Visibility,
};

use crate::syntax::{Parsed, tokens};

pub const CHANGED: &str = "the public interface changed: the reviewer records it with `cargo xtask api`";
pub const UNRECORDED: &str = "has no recorded public interface: the reviewer records it with `cargo xtask api`";
const RECORDS: &str = "proof/api";

struct Public {
    module: String,
    owner: Option<String>,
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

impl Public {
    fn note(&mut self, visibility: &Visibility, name: &str, shape: &str) {
        if public(visibility) {
            self.found.insert(format!("{}::{name} {shape}", self.module));
        }
    }

    fn note_fields(&mut self, name: &str, fields: &Fields) {
        for (place, field) in fields.iter().enumerate().filter(|(_, field)| public(&field.vis)) {
            let field_name = field.ident.as_ref().map_or_else(|| place.to_string(), ToString::to_string);
            self.found.insert(format!("{}::{name}.{field_name} field {}", self.module, tokens(&field.ty)));
        }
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
        }
    }
}

impl<'a> Visit<'a> for Public {
    fn visit_item_fn(&mut self, item: &'a ItemFn) {
        self.note(&item.vis, &item.sig.ident.to_string(), &tokens(&item.sig));
    }

    fn visit_item_struct(&mut self, item: &'a ItemStruct) {
        let name = item.ident.to_string();
        if public(&item.vis) {
            self.note(&item.vis, &name, &shaped("struct", &[tokens(&item.generics)]));
            self.note_fields(&name, &item.fields);
        }
    }

    fn visit_item_enum(&mut self, item: &'a ItemEnum) {
        let variants: Vec<String> = item.variants.iter().map(tokens).collect();
        let shape = shaped("enum", &[tokens(&item.generics), format!("{{{}}}", variants.join(", "))]);
        self.note(&item.vis, &item.ident.to_string(), &shape);
    }

    fn visit_item_trait(&mut self, item: &'a ItemTrait) {
        let name = item.ident.to_string();
        if public(&item.vis) {
            let bounds =
                if item.supertraits.is_empty() { String::new() } else { format!(": {}", tokens(&item.supertraits)) };
            let shape = shaped("trait", &[tokens(&item.generics), bounds]);
            self.note(&item.vis, &name, &shape);
            self.note_trait_items(&name, &item.items);
        }
    }

    fn visit_item_type(&mut self, item: &'a ItemType) {
        let shape = shaped("type", &[tokens(&item.generics), format!("= {}", tokens(&item.ty))]);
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
    }

    fn visit_item_use(&mut self, item: &'a ItemUse) {
        if public(&item.vis) {
            self.found.insert(format!("{} use {}", self.module, tokens(&item.tree)));
        }
    }

    fn visit_item_impl(&mut self, item: &'a ItemImpl) {
        if item.trait_.is_some() {
            return;
        }
        let Type::Path(named) = item.self_ty.as_ref() else { return };
        self.owner = named.path.segments.last().map(|last| last.ident.to_string());
        visit::visit_item_impl(self, item);
        self.owner = None;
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

fn module(inner: &str) -> String {
    let stem = inner.trim_end_matches(".rs").trim_end_matches("/mod");
    if stem == "lib" || stem == "main" { "crate".to_owned() } else { format!("crate::{}", stem.replace('/', "::")) }
}

#[must_use]
pub fn current(parsed: &[Parsed<'_>]) -> BTreeMap<String, BTreeSet<String>> {
    let mut packages: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for tree in parsed.iter().filter(|tree| tree.source.path.starts_with("crates/") && !tree.source.test()) {
        let Some((package, inner)) = tree.source.path.split_once("/src/") else { continue };
        let mut public = Public { module: module(inner), owner: None, found: BTreeSet::new() };
        public.visit_file(&tree.file);
        packages.entry(package.to_owned()).or_default().append(&mut public.found);
    }
    packages
}

fn record_path(root: &Path, package: &str) -> std::path::PathBuf {
    root.join(RECORDS).join(format!("{}.txt", package.rsplit('/').next().unwrap_or(package)))
}

#[must_use]
pub fn faults(root: &Path, parsed: &[Parsed<'_>]) -> Vec<String> {
    let mut found = Vec::new();
    for (package, names) in current(parsed) {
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
    for (package, names) in &packages {
        let lines: Vec<String> = names.iter().map(|name| format!("{name}\n")).collect();
        crate::files::replace(&record_path(root, package), lines.concat().as_bytes())?;
    }
    Ok(packages.len())
}
