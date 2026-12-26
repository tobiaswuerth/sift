use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::{fs, io};

use crate::files::{git, git_bytes, present};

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
pub const UNHOUSED: &str = "is no entry of a crate's folder, which holds Cargo.toml, src and tests alone: remove it, \
                            or move it into one of them";
pub const UNKEPT: &str = "is no file the gate keeps in this folder: remove it, or the reviewer adds it to the list in \
                          xtask/src/layout.rs";
pub const INDIRECT: &str = "is a symbolic link or a repository of its own: keep the files themselves here";
pub const ILLEGIBLE: &str = "holds bytes that are no UTF-8, so its links are unknown: save it as UTF-8";
pub const UNLINKED: &str = "is reached by no link: link it from docs/README.md, README.md or AGENTS.md, or from a \
                            document they lead to, or remove it";
const CRATE: &[&str] = &["Cargo.toml", "src", "tests"];
const HOUSES: &[House] = &[House { within: "crates/", depth: 3 }, House { within: "xtask/", depth: 2 }];
const KEEPING: &[&str] = &["hooks/", "proof/", "supply-chain/"];
const GATE_FILES: &[&str] = &[
    "hooks/commit-msg",
    "hooks/pre-commit",
    "hooks/pre-merge-commit",
    "hooks/pre-push",
    "proof/attacks.txt",
    "proof/seal",
    "supply-chain/audits.toml",
    "supply-chain/config.toml",
    "supply-chain/imports.lock",
];
const RECORD_FOLDERS: &[&str] = &["proof/api/", "proof/expectations/", "proof/ledger/"];
const INDIRECT_MODES: &[&str] = &["120000", "160000"];
pub const FENCES: &[&str] = &["```", "~~~"];
const ENTRANCES: &[&str] = &["docs/README.md", "README.md", "AGENTS.md"];
const DOCS_FOLDER: &str = "docs/";
const LINK: &str = "](";
const ELSEWHERE: &[&str] = &["http://", "https://", "mailto:"];

struct House {
    within: &'static str,
    depth: usize,
}

struct Listing {
    paths: Vec<String>,
    indirect: Vec<String>,
}

#[must_use]
pub fn strays(paths: &[String], listed: &[&str]) -> Vec<String> {
    let tops: BTreeSet<&str> = paths.iter().map(|path| path.split('/').next().unwrap_or(path)).collect();
    tops.into_iter().filter(|top| !listed.contains(top)).map(|top| format!("{top} {STRAY}")).collect()
}

#[must_use]
pub fn unhoused(paths: &[String]) -> Vec<String> {
    let misplaced = |path: &String| {
        let house = HOUSES.iter().find(|house| path.starts_with(house.within))?;
        let parts: Vec<&str> = path.split('/').take(house.depth).collect();
        let housed = parts.len() == house.depth && parts.last().is_some_and(|last| CRATE.contains(last));
        (!housed).then(|| parts.join("/"))
    };
    let entries: BTreeSet<String> = paths.iter().filter_map(misplaced).collect();
    entries.into_iter().map(|entry| format!("{entry} {UNHOUSED}")).collect()
}

#[must_use]
pub fn unkept(paths: &[String]) -> Vec<String> {
    let crates: BTreeSet<&str> = paths
        .iter()
        .filter_map(|path| path.strip_suffix("/Cargo.toml"))
        .map(|folder| folder.strip_prefix("crates/").unwrap_or(folder))
        .collect();
    let record = |path: &str| {
        let named = RECORD_FOLDERS.iter().find_map(|folder| path.strip_prefix(folder)?.strip_suffix(".txt"));
        named.is_some_and(|name| crates.contains(name))
    };
    let within = paths.iter().filter(|path| KEEPING.iter().any(|folder| path.starts_with(folder)));
    let foreign = within.filter(|path| !GATE_FILES.contains(&path.as_str()) && !record(path));
    foreign.map(|path| format!("{path} {UNKEPT}")).collect()
}

fn indirect(root: &Path) -> io::Result<Vec<String>> {
    let entries = git(root, &["ls-files", "-z", "--stage"])?;
    let led = entries.split('\0').filter(|entry| INDIRECT_MODES.iter().any(|mode| entry.starts_with(mode)));
    Ok(led.filter_map(|entry| entry.split_once('\t')).map(|(_, path)| format!("{path} {INDIRECT}")).collect())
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

#[derive(Default)]
struct Prose {
    kept: String,
    spanned: bool,
}

impl Prose {
    fn take(&mut self, line: &str) {
        let mut spanned = self.spanned && !line.trim().is_empty();
        let pieces = line.split('`').enumerate().filter(|(passed, _)| {
            spanned ^= *passed > 0;
            !spanned
        });
        self.kept.extend(pieces.map(|(_, piece)| piece).chain(["\n"]));
        self.spanned = spanned;
    }
}

fn prose(text: &str) -> String {
    let mut open: Option<&str> = None;
    let mut read = Prose::default();
    for line in text.lines() {
        let fence = FENCES.iter().copied().find(|fence| line.trim_start().starts_with(fence));
        if open.is_none() && fence.is_none() {
            read.take(line);
        } else if open.is_none() || open == fence {
            open = fence.filter(|_| open.is_none());
            read.spanned = false;
        }
    }
    read.kept
}

fn links(from: &str, text: &str) -> Vec<String> {
    let written = prose(text);
    let targets = written.split(LINK).skip(1).filter_map(|after| after.split(')').next());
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

type Documents = BTreeMap<String, String>;

fn texts(paths: &[String], read: &dyn Fn(&str) -> io::Result<String>) -> Result<Documents, Vec<String>> {
    let marked =
        |path: &&String| Path::new(path.as_str()).extension().is_some_and(|kind| kind.eq_ignore_ascii_case("md"));
    let mut unread = Vec::new();
    let mut held = Documents::new();
    for path in paths.iter().filter(marked) {
        match read(path) {
            Ok(text) => drop(held.insert(path.clone(), text)),
            Err(error) if error.kind() == io::ErrorKind::InvalidData => unread.push(format!("{path} {ILLEGIBLE}")),
            Err(error) => unread.push(format!("{path} cannot be read, so its links are unknown: {error}")),
        }
    }
    if unread.is_empty() { Ok(held) } else { Err(unread) }
}

fn judged(root: &Path, listed: io::Result<Vec<String>>, read: &dyn Fn(&str) -> io::Result<String>) -> Vec<String> {
    let listed = listed.and_then(|paths| Ok(Listing { indirect: indirect(root)?, paths }));
    let Listing { paths, indirect } = match listed {
        Ok(listing) => listing,
        Err(error) => return vec![format!("git cannot list the files of the repository: {error}")],
    };
    let mut found = strays(&paths, TOP);
    found.extend(unhoused(&paths));
    found.extend(unkept(&paths));
    found.extend(indirect);
    found.extend(texts(&paths, read).map_or_else(|unread| unread, |held| unlinked(&paths, &held)));
    found
}

#[must_use]
pub fn faults(root: &Path) -> Vec<String> {
    let there = |mut paths: Vec<String>| {
        paths.retain(|path| root.join(path).symlink_metadata().is_ok());
        paths
    };
    let read = |path: &str| fs::read_to_string(root.join(path));
    judged(root, present(root).map(there), &read)
}

#[must_use]
pub fn staged_faults(root: &Path) -> Vec<String> {
    let listed = git(root, &["ls-files", "-z", "--cached"]);
    let paths = listed.map(|said| said.split('\0').filter(|path| !path.is_empty()).map(str::to_owned).collect());
    judged(root, paths, &|path| {
        let held = git_bytes(root, &["show", &format!(":{path}")])?;
        String::from_utf8(held).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    })
}
