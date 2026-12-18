use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::seal::hashed;
use crate::syntax::{Function, Parsed, functions};

pub const MOVED: &str = "an expectation changed or went away: the reviewer signs it with `cargo xtask sign` and says \
                         why in the commit";
const SIGNED: &str = "proof/expectations";
const GOLDEN: &str = "tests/golden";
const FRESH: &str = ".new";

type Signed = BTreeMap<String, String>;

fn dense(lines: &[String]) -> String {
    lines.concat().chars().filter(|letter| !letter.is_whitespace()).collect()
}

fn tests(parsed: &[Parsed<'_>], into: &mut BTreeMap<String, Signed>) {
    for tree in parsed.iter().filter(|tree| tree.source.path.starts_with("crates/") && tree.source.test()) {
        let Some((package, inner)) = tree.source.path.split_once("/tests/") else { continue };
        for function in functions(tree).iter().filter(|function| Function::test(function)) {
            let Some(lines) = function.lines() else { continue };
            let text = dense(tree.source.lines.get(lines).unwrap_or_default());
            let key = format!("tests/{inner}::{}", function.name());
            into.entry(package.to_owned()).or_default().insert(key, format!("{:016x}", hashed(text.as_bytes())));
        }
    }
}

fn goldens(root: &Path, into: &mut BTreeMap<String, Signed>) -> io::Result<()> {
    let crates = root.join("crates");
    if !crates.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(crates)? {
        let folder = entry?.path();
        let golden = folder.join(GOLDEN);
        if !golden.is_dir() {
            continue;
        }
        let package =
            format!("crates/{}", folder.file_name().map_or_else(Default::default, |name| name.to_string_lossy()));
        for file in fs::read_dir(golden)? {
            let path = file?.path();
            let name = path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            if !name.ends_with(FRESH) {
                let hash = format!("{:016x}", hashed(&fs::read(&path)?));
                into.entry(package.clone()).or_default().insert(format!("golden/{name}"), hash);
            }
        }
    }
    Ok(())
}

pub fn current(root: &Path, parsed: &[Parsed<'_>]) -> io::Result<BTreeMap<String, Signed>> {
    let mut found = BTreeMap::new();
    tests(parsed, &mut found);
    goldens(root, &mut found)?;
    Ok(found)
}

fn signed_path(root: &Path, package: &str) -> PathBuf {
    root.join(SIGNED).join(format!("{}.txt", package.rsplit('/').next().unwrap_or(package)))
}

fn signed(root: &Path, package: &str) -> Signed {
    let text = fs::read_to_string(signed_path(root, package)).unwrap_or_default();
    let pairs = text.lines().filter_map(|line| line.split_once(' '));
    pairs.map(|(hash, key)| (key.to_owned(), hash.to_owned())).collect()
}

pub fn faults(root: &Path, parsed: &[Parsed<'_>]) -> io::Result<Vec<String>> {
    let now = current(root, parsed)?;
    let mut found = Vec::new();
    for package in now.keys().chain([&String::new()]).filter(|package| !package.is_empty()) {
        let held = now.get(package);
        for (key, hash) in signed(root, package) {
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
