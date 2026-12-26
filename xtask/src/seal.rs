use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use crate::files::{git, present, private_list};

pub const SEAL: &str = "proof/seal";
pub const SEALED: &[&str] = &[
    "xtask",
    "hooks",
    ".claude",
    ".cargo",
    ".config",
    "Cargo.toml",
    "clippy.toml",
    "deny.toml",
    "rustfmt.toml",
    "rust-toolchain.toml",
    ".gitignore",
    ".gitleaks.toml",
    ".gitattributes",
    "AGENTS.md",
    "supply-chain",
];
pub const HASH_LETTERS: usize = 32;

#[must_use]
pub fn hashed_whole(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().chars().take(HASH_LETTERS).collect()
}

#[must_use]
pub fn hashed(bytes: &[u8]) -> String {
    let kept: Vec<u8> = bytes.iter().copied().filter(|byte| *byte != b'\r').collect();
    hashed_whole(&kept)
}

#[must_use]
pub fn within(path: &str, top: &str) -> bool {
    path == top || path.strip_prefix(top).is_some_and(|rest| rest.starts_with('/'))
}

fn hashes(root: &Path, paths: &[String]) -> io::Result<BTreeMap<String, String>> {
    let mut found = BTreeMap::new();
    for path in paths.iter().filter(|path| root.join(path).is_file()) {
        found.insert(path.clone(), hashed(&fs::read(root.join(path))?));
    }
    Ok(found)
}

fn sealed_hashes(root: &Path) -> io::Result<BTreeMap<String, String>> {
    let mut gate = present(root)?;
    gate.retain(|path| SEALED.iter().any(|top| within(path, top)));
    hashes(root, &gate)
}

fn listed(hashes: &BTreeMap<String, String>) -> String {
    let lines: Vec<String> = hashes.iter().map(|(path, hash)| format!("{hash} {path}\n")).collect();
    lines.concat()
}

pub fn seal(root: &Path) -> io::Result<()> {
    crate::files::replace(&root.join(SEAL), listed(&sealed_hashes(root)?).as_bytes())
}

#[must_use]
pub fn faults(root: &Path) -> Vec<String> {
    let now = match sealed_hashes(root) {
        Ok(now) => now,
        Err(error) => return vec![format!("the gate's files cannot be read: {error}")],
    };
    unsealed(&now, &fs::read_to_string(root.join(SEAL)).unwrap_or_default())
}

#[must_use]
pub fn unsealed(now: &BTreeMap<String, String>, sealed: &str) -> Vec<String> {
    let sealed = sealed.replace('\r', "");
    let hashed = |hash: &str| hash.len() == HASH_LETTERS && hash.chars().all(|letter| letter.is_ascii_hexdigit());
    let pairs = sealed.lines().filter_map(|line| line.split_once(' ')).filter(|(hash, _)| hashed(hash));
    let before: BTreeMap<&str, &str> = pairs.map(|(hash, path)| (path, hash)).collect();
    let advice = "only the reviewer changes the gate, and seals it with `cargo xtask seal`";
    let mut found = Vec::new();
    for (path, hash) in now {
        if before.get(path.as_str()).copied() != Some(hash.as_str()) {
            found.push(format!("{path} differs from what was sealed: {advice}"));
        }
    }
    let gone = before.keys().filter(|path| !now.contains_key(**path));
    found.extend(gone.map(|path| format!("{path} was sealed and is gone: {advice}")));
    found
}

fn lying(root: &Path) -> io::Result<String> {
    let mut files = present(root)?;
    files.retain(|path| !within(path, "target"));
    Ok(listed(&hashes(root, &files)?))
}

pub fn files_print(root: &Path) -> io::Result<String> {
    Ok(hashed(lying(root)?.as_bytes()))
}

pub fn fingerprint(root: &Path) -> io::Result<String> {
    let mut whole = lying(root)?;
    whole.push_str(&git(root, &["ls-files", "--stage"])?);
    whole.push_str(&fs::read_to_string(private_list(root)?).unwrap_or_default());
    Ok(hashed(whole.as_bytes()))
}
