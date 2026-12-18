use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

use syn::visit::{self, Visit};
use syn::{
    Fields, ImplItemFn, ItemConst, ItemEnum, ItemFn, ItemImpl, ItemMod, ItemStatic, ItemStruct, ItemTrait, ItemType,
    Type, Visibility,
};

use crate::syntax::Parsed;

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

impl Public {
    fn note(&mut self, visibility: &Visibility, name: &str, kind: &str) {
        if public(visibility) {
            self.found.insert(format!("{}::{name} {kind}", self.module));
        }
    }
}

impl<'a> Visit<'a> for Public {
    fn visit_item_fn(&mut self, item: &'a ItemFn) {
        self.note(&item.vis, &item.sig.ident.to_string(), "fn");
    }

    fn visit_item_struct(&mut self, item: &'a ItemStruct) {
        let name = item.ident.to_string();
        self.note(&item.vis, &name, "struct");
        if let Fields::Named(fields) = &item.fields {
            for field in fields.named.iter().filter(|field| public(&field.vis)) {
                let field_name = field.ident.as_ref().map_or_else(String::new, ToString::to_string);
                self.found.insert(format!("{}::{name}.{field_name} field", self.module));
            }
        }
    }

    fn visit_item_enum(&mut self, item: &'a ItemEnum) {
        self.note(&item.vis, &item.ident.to_string(), "enum");
    }

    fn visit_item_trait(&mut self, item: &'a ItemTrait) {
        self.note(&item.vis, &item.ident.to_string(), "trait");
    }

    fn visit_item_type(&mut self, item: &'a ItemType) {
        self.note(&item.vis, &item.ident.to_string(), "type");
    }

    fn visit_item_const(&mut self, item: &'a ItemConst) {
        self.note(&item.vis, &item.ident.to_string(), "const");
    }

    fn visit_item_static(&mut self, item: &'a ItemStatic) {
        self.note(&item.vis, &item.ident.to_string(), "static");
    }

    fn visit_item_mod(&mut self, item: &'a ItemMod) {
        self.note(&item.vis, &item.ident.to_string(), "mod");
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
        self.note(&item.vis, &format!("{owner}::{}", item.sig.ident), "fn");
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
        fs::write(record_path(root, package), lines.concat())?;
    }
    Ok(packages.len())
}
