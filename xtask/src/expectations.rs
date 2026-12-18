use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::files::walked;
use crate::seal::hashed;
use crate::syntax::{Parsed, dense, functions};

pub const MOVED: &str = "an expectation changed or went away: the reviewer signs it with `cargo xtask sign` and says \
                         why in the commit";
const SIGNED: &str = "proof/expectations";
const GOLDEN: &str = "tests/golden/";
const FRESH: &str = ".new";

type Signed = BTreeMap<String, String>;

fn gather_expectations(parsed: &[Parsed<'_>], into: &mut BTreeMap<String, Signed>) {
    let held =
        |tree: &&Parsed<'_>| tree.source.path.starts_with("crates/") && (tree.source.test() || tree.source.support());
    for tree in parsed.iter().filter(held) {
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        for function in functions(tree) {
            let Some(lines) = function.whole() else { continue };
            let text = dense(&tree.source.lines.get(lines).unwrap_or_default().concat());
            let plain = format!("{}::{}", tree.source.within(), function.qualified());
            let count = seen.entry(plain.clone()).or_default();
            *count = usize::saturating_add(*count, 1);
            let key = if *count > 1 { format!("{plain}#{count}") } else { plain };
            into.entry(tree.source.package()).or_default().insert(key, format!("{:016x}", hashed(text.as_bytes())));
        }
    }
}

fn goldens(root: &Path, into: &mut BTreeMap<String, Signed>) -> io::Result<()> {
    if !root.join("crates").is_dir() {
        return Ok(());
    }
    for path in walked(root, "crates")? {
        let Some((package, inner)) = path.strip_prefix("crates/").and_then(|rest| rest.split_once('/')) else {
            continue;
        };
        let Some(name) = inner.strip_prefix(GOLDEN).filter(|name| !name.ends_with(FRESH)) else { continue };
        let hash = format!("{:016x}", hashed(&fs::read(root.join(&path))?));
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

fn signed(root: &Path, package: &str) -> io::Result<Signed> {
    let text = fs::read_to_string(signed_path(root, package))?;
    let pairs = text.lines().filter_map(|line| line.split_once(' '));
    Ok(pairs.map(|(hash, key)| (key.to_owned(), hash.to_owned())).collect())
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

pub fn faults(root: &Path, parsed: &[Parsed<'_>]) -> io::Result<Vec<String>> {
    let now = current(root, parsed)?;
    let mut packages = recorded(root)?;
    packages.retain(|package| !now.contains_key(package));
    packages.extend(now.keys().filter(|package| signed_path(root, package).is_file()).cloned());
    packages.sort();
    let mut found = Vec::new();
    for package in packages {
        let held = now.get(&package);
        for (key, hash) in signed(root, &package)? {
            if held.and_then(|held| held.get(&key)) != Some(&hash) {
                found.push(format!("{package}: {key}: {MOVED}"));
            }
        }
    }
    Ok(found)
}

pub fn sign(root: &Path, parsed: &[Parsed<'_>]) -> io::Result<usize> {
    let now = current(root, parsed)?;
    fs::create_dir_all(root.join(SIGNED))?;
    for (package, held) in &now {
        let lines: Vec<String> = held.iter().map(|(key, hash)| format!("{hash} {key}\n")).collect();
        fs::write(signed_path(root, package), lines.concat())?;
    }
    Ok(now.values().map(BTreeMap::len).sum())
}
