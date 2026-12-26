use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use syn::visit::{self, Visit};
use syn::{
    ImplItem, ItemConst, ItemEnum, ItemFn, ItemImpl, ItemMod, ItemStatic, ItemStruct, ItemTrait, ItemType, ItemUnion,
};

use crate::files::{present, relative, walked};
use crate::ledger;
use crate::seal::{hashed, hashed_whole};
use crate::syntax::{Parsed, keyed, tokens};

pub const MOVED: &str = "an expectation changed or went away: the reviewer signs it with `cargo xtask sign` and says \
                         why in the commit";
pub const NEVER_SIGNED: &str = "was never signed, so it could be weakened or removed without a word: the reviewer \
                                signs it with `cargo xtask sign`";
pub const UNSIGNED: &str = "has tests and no record of them: the reviewer signs them with `cargo xtask sign`";
pub const MALFORMED: &str = "holds no hash and expectation: the reviewer records them anew with `cargo xtask sign`";
pub const PROVEN: &str = "functions were proven by its tests as they were signed: what a changed one alone caught is \
                          owed again once its mark in the ledger is `-`";
const SIGNED: &str = "proof/expectations";
const GOLDEN: &str = "tests/golden/";
const FRESH: &str = ".new";

type Signed = BTreeMap<String, String>;

#[derive(Default)]
struct Surroundings {
    module: String,
    seen: BTreeMap<String, usize>,
    found: Signed,
}

impl Surroundings {
    fn note(&mut self, kind: &str, name: &str, text: String) {
        let plain = format!("{}{kind} {name}", self.module);
        let count = self.seen.entry(plain.clone()).or_default();
        *count = usize::saturating_add(*count, 1);
        let key = if *count > 1 { format!("{plain}#{count}") } else { plain };
        self.found.insert(key, text);
    }
}

impl<'a> Visit<'a> for Surroundings {
    fn visit_item_fn(&mut self, _: &'a ItemFn) {}

    fn visit_item_const(&mut self, item: &'a ItemConst) {
        self.note("const", &item.ident.to_string(), tokens(item));
    }

    fn visit_item_static(&mut self, item: &'a ItemStatic) {
        self.note("static", &item.ident.to_string(), tokens(item));
    }

    fn visit_item_struct(&mut self, item: &'a ItemStruct) {
        self.note("struct", &item.ident.to_string(), tokens(item));
    }

    fn visit_item_enum(&mut self, item: &'a ItemEnum) {
        self.note("enum", &item.ident.to_string(), tokens(item));
    }

    fn visit_item_union(&mut self, item: &'a ItemUnion) {
        self.note("union", &item.ident.to_string(), tokens(item));
    }

    fn visit_item_type(&mut self, item: &'a ItemType) {
        self.note("type", &item.ident.to_string(), tokens(item));
    }

    fn visit_item_trait(&mut self, item: &'a ItemTrait) {
        self.note("trait", &item.ident.to_string(), tokens(item));
    }

    fn visit_item_impl(&mut self, item: &'a ItemImpl) {
        let promised = item.trait_.as_ref().map_or_else(String::new, |promise| format!("{} for ", tokens(&promise.0)));
        let shape = format!("{promised}{}", tokens(&item.self_ty));
        let above = item.attrs.iter().map(tokens);
        let generics = [tokens(&item.generics), tokens(&item.generics.where_clause)];
        let held = item.items.iter().filter(|held| !matches!(held, ImplItem::Fn(_))).map(tokens);
        self.note("impl", &shape, above.chain(generics).chain(held).collect());
    }

    fn visit_item_mod(&mut self, item: &'a ItemMod) {
        let head = item.attrs.iter().map(tokens).chain([tokens(&item.semi)]).collect();
        self.note("mod", &item.ident.to_string(), head);
        let within = format!("{}{}::", self.module, item.ident);
        let above = std::mem::replace(&mut self.module, within);
        visit::visit_item_mod(self, item);
        self.module = above;
    }
}

fn gather_expectations(parsed: &[Parsed<'_>], into: &mut BTreeMap<String, Signed>) {
    let held =
        |tree: &&Parsed<'_>| tree.source.path.starts_with("crates/") && (tree.source.test() || tree.source.support());
    for tree in parsed.iter().filter(held) {
        let above: String = tree.file.attrs.iter().map(tokens).collect();
        let signed = into.entry(tree.source.package()).or_default();
        for function in keyed(tree, "::") {
            signed.insert(function.key, hashed(format!("{above}{}", function.text).as_bytes()));
        }
        let mut items = Surroundings::default();
        items.visit_file(&tree.file);
        for (name, text) in items.found {
            signed.insert(format!("{}::{name}", tree.source.within()), hashed(format!("{above}{text}").as_bytes()));
        }
    }
}

fn told<T>(what: &str, read: io::Result<T>) -> io::Result<T> {
    read.map_err(|error| io::Error::new(error.kind(), format!("{what}: {error}")))
}

fn goldens(root: &Path, into: &mut BTreeMap<String, Signed>) -> io::Result<()> {
    if !root.join("crates").is_dir() {
        return Ok(());
    }
    for path in present(root)?.into_iter().filter(|path| root.join(path).is_file()) {
        let Some((package, inner)) = path.strip_prefix("crates/").and_then(|rest| rest.split_once('/')) else {
            continue;
        };
        let Some(name) = inner.strip_prefix(GOLDEN).filter(|name| !name.ends_with(FRESH)) else { continue };
        let hash = hashed_whole(&told(&path, fs::read(root.join(&path)))?);
        into.entry(format!("crates/{package}")).or_default().insert(format!("golden/{name}"), hash);
    }
    Ok(())
}

pub fn current(root: &Path, parsed: &[Parsed<'_>]) -> io::Result<BTreeMap<String, Signed>> {
    let mut found = BTreeMap::new();
    gather_expectations(parsed, &mut found);
    goldens(root, &mut found)?;
    Ok(found)
}

fn signed_path(root: &Path, package: &str) -> PathBuf {
    root.join(SIGNED).join(format!("{}.txt", package.rsplit('/').next().unwrap_or(package)))
}

fn recorded(root: &Path) -> io::Result<Vec<String>> {
    if !root.join(SIGNED).is_dir() {
        return Ok(Vec::new());
    }
    let names = walked(root, SIGNED)?.into_iter().filter_map(|path| {
        let name = path.rsplit('/').next()?.strip_suffix(".txt")?.to_owned();
        Some(format!("crates/{name}"))
    });
    Ok(names.collect())
}

fn moved(root: &Path, package: &str, held: &Signed) -> io::Result<Vec<String>> {
    let path = signed_path(root, package);
    if !path.is_file() {
        return Ok(vec![format!("{package} {UNSIGNED}")]);
    }
    let mut found = Vec::new();
    for (number, line) in (1_usize..).zip(told(&relative(root, &path), fs::read_to_string(&path))?.lines()) {
        match line.split_once(' ') {
            Some((hash, key)) if held.get(key).is_some_and(|now| now == hash) => {}
            Some((_, key)) => found.push(format!("{package}: {key}: {MOVED}")),
            None => found.push(format!("{}:{number} {MALFORMED}", relative(root, &path))),
        }
    }
    let rows = told(&format!("the ledger of {package}"), ledger::read(root, package))?;
    let proven = rows.values().filter(|row| row.proven()).count();
    if !found.is_empty() && proven > 0 {
        found.push(format!("{package}: {proven} {PROVEN}"));
    }
    Ok(found)
}

pub fn faults(root: &Path, parsed: &[Parsed<'_>]) -> io::Result<Vec<String>> {
    let now = current(root, parsed)?;
    let packages: BTreeSet<String> = recorded(root)?.into_iter().chain(now.keys().cloned()).collect();
    let mut found = Vec::new();
    for package in packages {
        found.extend(moved(root, &package, now.get(&package).unwrap_or(&Signed::new()))?);
    }
    Ok(found)
}

fn signed_keys(root: &Path, package: &str) -> BTreeSet<String> {
    let held = fs::read_to_string(signed_path(root, package)).unwrap_or_default();
    held.lines().filter_map(|line| line.split_once(' ')).map(|(_, key)| key.to_owned()).collect()
}

pub fn unsigned(root: &Path, parsed: &[Parsed<'_>]) -> io::Result<Vec<String>> {
    let mut found = Vec::new();
    for (package, held) in current(root, parsed)? {
        let signed = signed_keys(root, &package);
        let fresh = held.keys().filter(|key| !signed.contains(*key));
        found.extend(fresh.map(|key| format!("{package}: {key}: {NEVER_SIGNED}")));
    }
    Ok(found)
}

pub fn sign(root: &Path, parsed: &[Parsed<'_>]) -> io::Result<usize> {
    let now = current(root, parsed)?;
    fs::create_dir_all(root.join(SIGNED))?;
    for gone in recorded(root)?.into_iter().filter(|package| !now.contains_key(package)) {
        fs::remove_file(signed_path(root, &gone))?;
    }
    for (package, held) in &now {
        let lines: Vec<String> = held.iter().map(|(key, hash)| format!("{hash} {key}\n")).collect();
        crate::files::replace(&signed_path(root, package), lines.concat().as_bytes())?;
    }
    Ok(now.values().map(BTreeMap::len).sum())
}
