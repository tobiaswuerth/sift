use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::{fs, io};

use crate::files::{git, present};

pub const TOP: &[&str] = &[
    ".cargo",
    ".config",
    ".gitattributes",
    ".gitignore",
    ".gitleaks.toml",
    "AGENTS.md",
    "Cargo.lock",
    "Cargo.toml",
    "LICENSE",
    "README.md",
    "clippy.toml",
    "crates",
    "deny.toml",
    "docs",
    "hooks",
    "proof",
    "rust-toolchain.toml",
    "rustfmt.toml",
    "supply-chain",
    "xtask",
];
pub const STRAY: &str = "is no entry of the repository's top folder: remove it, or the reviewer adds it to the list \
                         in xtask/src/layout.rs";
pub const UNLINKED: &str = "is linked from no document: link it from docs/README.md or from a document linked \
                            there, or remove it";
const ENTRANCES: &[&str] = &["docs/README.md", "README.md", "AGENTS.md"];
const DOCS_FOLDER: &str = "docs/";
const LINK: &str = "](";
const ELSEWHERE: &[&str] = &["http://", "https://", "mailto:"];

#[must_use]
pub fn strays(paths: &[String], listed: &[&str]) -> Vec<String> {
    let tops: BTreeSet<&str> = paths.iter().map(|path| path.split('/').next().unwrap_or(path)).collect();
    tops.into_iter().filter(|top| !listed.contains(top)).map(|top| format!("{top} {STRAY}")).collect()
}

fn resolved(from: &str, target: &str) -> Option<String> {
    let written = target.split(['#', ' ']).next().filter(|written| !written.is_empty())?;
    if ELSEWHERE.iter().any(|scheme| written.starts_with(scheme)) {
        return None;
    }
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for part in written.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            name => parts.push(name),
        }
    }
    Some(parts.join("/"))
}

fn links(from: &str, text: &str) -> Vec<String> {
    let targets = text.split(LINK).skip(1).filter_map(|after| after.split(')').next());
    targets.filter_map(|target| resolved(from, target)).collect()
}

#[must_use]
pub fn unlinked(paths: &[String], texts: &BTreeMap<String, String>) -> Vec<String> {
    let mut reached: BTreeSet<String> = BTreeSet::new();
    let mut waiting: Vec<String> = ENTRANCES.iter().map(|entrance| (*entrance).to_owned()).collect();
    while let Some(document) = waiting.pop() {
        if !reached.insert(document.clone()) {
            continue;
        }
        let text = texts.get(&document).map_or("", String::as_str);
        waiting.extend(links(&document, text));
    }
    let lying = paths.iter().filter(|path| path.starts_with(DOCS_FOLDER) && !reached.contains(*path));
    lying.map(|path| format!("{path} {UNLINKED}")).collect()
}

fn read(root: &Path, paths: &[String]) -> BTreeMap<String, String> {
    let marked =
        |path: &&String| Path::new(path.as_str()).extension().is_some_and(|kind| kind.eq_ignore_ascii_case("md"));
    let documents = paths.iter().filter(marked);
    documents.filter_map(|path| Some((path.clone(), fs::read_to_string(root.join(path)).ok()?))).collect()
}

fn judged(root: &Path, listed: io::Result<Vec<String>>) -> Vec<String> {
    let paths = match listed {
        Ok(paths) => paths,
        Err(error) => return vec![format!("git cannot list the files of the repository: {error}")],
    };
    let mut found = strays(&paths, TOP);
    found.extend(unlinked(&paths, &read(root, &paths)));
    found
}

#[must_use]
pub fn faults(root: &Path) -> Vec<String> {
    judged(root, present(root))
}

#[must_use]
pub fn staged_faults(root: &Path) -> Vec<String> {
    let listed = git(root, &["ls-files", "-z", "--cached"]);
    judged(root, listed.map(|said| said.split('\0').filter(|path| !path.is_empty()).map(str::to_owned).collect()))
}
