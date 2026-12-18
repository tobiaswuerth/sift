use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::files::{git, git_folder, present, private_list};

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
    ".gitleaks.toml",
    "AGENTS.md",
    "supply-chain",
];
const STAMP: &str = "target/gate-stamp";
const BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0000_0100_0000_01b3;

#[must_use]
pub fn hashed(bytes: &[u8]) -> u64 {
    let kept = bytes.iter().filter(|byte| **byte != b'\r');
    kept.fold(BASIS, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(PRIME))
}

fn within(path: &str, top: &str) -> bool {
    path == top || path.strip_prefix(top).is_some_and(|rest| rest.starts_with('/'))
}

fn hashes(root: &Path, paths: &[String]) -> io::Result<BTreeMap<String, u64>> {
    let mut found = BTreeMap::new();
    for path in paths.iter().filter(|path| *path != SEAL && root.join(path).is_file()) {
        found.insert(path.clone(), hashed(&fs::read(root.join(path))?));
    }
    Ok(found)
}

fn sealed_hashes(root: &Path) -> io::Result<BTreeMap<String, u64>> {
    let mut gate = present(root)?;
    gate.retain(|path| SEALED.iter().any(|top| within(path, top)));
    hashes(root, &gate)
}

fn listed(hashes: &BTreeMap<String, u64>) -> String {
    let lines: Vec<String> = hashes.iter().map(|(path, hash)| format!("{hash:016x} {path}\n")).collect();
    lines.concat()
}

const GUARD_FOLDER: &str = "sift-guard";

pub fn place_guard(root: &Path, program: &Path) -> io::Result<PathBuf> {
    let folder = git_folder(root)?.join(GUARD_FOLDER);
    fs::create_dir_all(&folder)?;
    let placed = folder.join(program.file_name().unwrap_or_default());
    fs::copy(program, &placed)?;
    Ok(placed)
}

pub fn seal(root: &Path) -> io::Result<()> {
    let path = root.join(SEAL);
    fs::create_dir_all(path.parent().unwrap_or(root))?;
    fs::write(path, listed(&sealed_hashes(root)?))
}

#[must_use]
pub fn faults(root: &Path) -> Vec<String> {
    let now = match sealed_hashes(root) {
        Ok(now) => now,
        Err(error) => return vec![format!("the gate's files cannot be read: {error}")],
    };
    let sealed = fs::read_to_string(root.join(SEAL)).unwrap_or_default().replace('\r', "");
    let hashed = |hash: &str| hash.len() == 16 && hash.chars().all(|letter| letter.is_ascii_hexdigit());
    let pairs = sealed.lines().filter_map(|line| line.split_once(' ')).filter(|(hash, _)| hashed(hash));
    let before: BTreeMap<&str, &str> = pairs.map(|(hash, path)| (path, hash)).collect();
    let advice = "only the reviewer changes the gate, and seals it with `cargo xtask seal`";
    let mut found = Vec::new();
    for (path, hash) in &now {
        if before.get(path.as_str()).copied() != Some(format!("{hash:016x}").as_str()) {
            found.push(format!("{path} differs from what was sealed: {advice}"));
        }
    }
    let gone = before.keys().filter(|path| !now.contains_key(**path));
    found.extend(gone.map(|path| format!("{path} was sealed and is gone: {advice}")));
    found
}

pub fn fingerprint(root: &Path) -> io::Result<String> {
    let mut files = present(root)?;
    files.retain(|path| !within(path, "target"));
    let mut whole = listed(&hashes(root, &files)?);
    whole.push_str(&git(root, &["ls-files", "--stage"])?);
    whole.push_str(&fs::read_to_string(private_list(root)?).unwrap_or_default());
    Ok(format!("{:016x}", hashed(whole.as_bytes())))
}

#[must_use]
pub fn stamped(root: &Path) -> bool {
    let held = fs::read_to_string(root.join(STAMP)).ok();
    held.is_some() && held == fingerprint(root).ok()
}

pub fn stamp(root: &Path) -> io::Result<()> {
    let path = root.join(STAMP);
    fs::create_dir_all(path.parent().unwrap_or(root))?;
    fs::write(path, fingerprint(root)?)
}
