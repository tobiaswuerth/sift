use std::fs;
use std::path::Path;

use crate::files::{present, walked};
use crate::guard::WORKTREES;

pub const SHADOW: &str = "a configuration beside the gate's own changes how a check runs: remove it";
pub const SILENCED: &str = "a secret scan is met, not silenced: remove the marker and the secret";
const GATED: &[&str] = &[
    "clippy.toml",
    ".clippy.toml",
    "rustfmt.toml",
    ".rustfmt.toml",
    "deny.toml",
    ".gitleaks.toml",
    ".gitleaksignore",
    "rust-toolchain",
    "rust-toolchain.toml",
    "build.rs",
];
const CONFIG_FOLDERS: &[&str] = &[".cargo", ".config"];
const OWN: &[&str] = &[
    "clippy.toml",
    "rustfmt.toml",
    "deny.toml",
    ".gitleaks.toml",
    "rust-toolchain.toml",
    ".cargo/config.toml",
    ".config/nextest.toml",
];
const MARKER: &str = "gitleaks:allow";
const GATE_FOLDER: &str = "xtask/";

fn shadowing(path: &str) -> bool {
    let mut parts = path.split('/');
    let name = parts.next_back().unwrap_or_default();
    let foldered = parts.any(|part| CONFIG_FOLDERS.contains(&part));
    (GATED.contains(&name) || foldered) && !OWN.contains(&path)
}

#[must_use]
pub fn faults(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    match walked(root, "") {
        Ok(all) => {
            let shadows = all.into_iter().filter(|path| shadowing(path) && !path.starts_with(WORKTREES));
            found.extend(shadows.map(|path| format!("{path}: {SHADOW}")));
        }
        Err(error) => found.push(format!("the repository's files cannot be listed: {error}")),
    }
    let listed = match present(root) {
        Ok(listed) => listed,
        Err(error) => return [found, vec![format!("git cannot list the repository's files: {error}")]].concat(),
    };
    for path in listed.into_iter().filter(|path| !path.starts_with(GATE_FOLDER) && root.join(path).is_file()) {
        match fs::read(root.join(&path)) {
            Ok(bytes) if String::from_utf8_lossy(&bytes).contains(MARKER) => {
                found.push(format!("{path}: {MARKER}: {SILENCED}"));
            }
            Ok(_) => {}
            Err(error) => found.push(format!("{path} cannot be read: {error}")),
        }
    }
    found
}
