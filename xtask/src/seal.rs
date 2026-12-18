use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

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
    "AGENTS.md",
    "supply-chain",
];
const WHOLE: &[&str] = &["crates", "docs", "proof", "Cargo.lock", "README.md"];
const STAMP: &str = "target/gate-stamp";
const BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0000_0100_0000_01b3;

#[must_use]
pub fn hashed(bytes: &[u8]) -> u64 {
    let kept = bytes.iter().filter(|byte| **byte != b'\r');
    kept.fold(BASIS, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(PRIME))
}

fn gather(root: &Path, at: &Path, found: &mut BTreeMap<String, u64>) -> io::Result<()> {
    if at.is_dir() {
        for entry in fs::read_dir(at)? {
            gather(root, &entry?.path(), found)?;
        }
    } else if at.is_file() {
        let relative = at.strip_prefix(root).unwrap_or(at).to_string_lossy().replace('\\', "/");
        found.insert(relative, hashed(&fs::read(at)?));
    }
    Ok(())
}

fn hashes(root: &Path, tops: &[&str]) -> io::Result<BTreeMap<String, u64>> {
    let mut found = BTreeMap::new();
    for top in tops {
        gather(root, &root.join(top), &mut found)?;
    }
    found.remove(SEAL);
    Ok(found)
}

fn listed(hashes: &BTreeMap<String, u64>) -> String {
    let lines: Vec<String> = hashes.iter().map(|(path, hash)| format!("{hash:016x} {path}\n")).collect();
    lines.concat()
}

pub fn seal(root: &Path) -> io::Result<()> {
    let path = root.join(SEAL);
    fs::create_dir_all(path.parent().unwrap_or(root))?;
    fs::write(path, listed(&hashes(root, SEALED)?))
}

#[must_use]
pub fn faults(root: &Path) -> Vec<String> {
    let now = match hashes(root, SEALED) {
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
    let all: Vec<&str> = SEALED.iter().chain(WHOLE).copied().collect();
    Ok(format!("{:016x}", hashed(listed(&hashes(root, &all)?).as_bytes())))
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
