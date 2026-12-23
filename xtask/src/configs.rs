use std::fs;
use std::path::Path;

use crate::children::FLAGS;
use crate::files::{present, walked};
use crate::guard::WORKTREES;

pub const SHADOW: &str = "a configuration beside the gate's own changes how a check runs: remove it";
pub const SILENCED: &str = "a secret scan is met, not silenced: remove the marker and the secret";
pub const GLOBAL_THREADS: &str = "a global test-threads is refused: give heavy tests a test-group with max-threads";
pub const OTHER_FLAGS: &str = "the one compiler flag is `--cfg mail_parser_checked_str`, by which the mail library checks \
                               every text it hands out; any other changes how a check runs: keep exactly that one";
pub(crate) const RUNNER: &str = ".config/nextest.toml";
const COMPILER: &str = ".cargo/config.toml";
const OWN_FLAGS: &str = "build.rustflags";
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
const OWN: &[&str] =
    &["clippy.toml", "rustfmt.toml", "deny.toml", ".gitleaks.toml", "rust-toolchain.toml", COMPILER, RUNNER];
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
    found.extend(runner(root));
    found.extend(compiler(root));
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

fn places(value: &toml::Value, key: &str, at: &str) -> Vec<String> {
    let toml::Value::Table(table) = value else { return Vec::new() };
    let inner = table.iter().flat_map(|(name, held)| {
        let place = if at.is_empty() { name.clone() } else { format!("{at}.{name}") };
        let within = places(held, key, &place);
        (name == key).then_some(place).into_iter().chain(within)
    });
    inner.collect()
}

fn judged(root: &Path, path: &str, judge: impl Fn(&toml::Value) -> Vec<String>) -> Vec<String> {
    let Ok(text) = fs::read_to_string(root.join(path)) else { return Vec::new() };
    match toml::from_str::<toml::Value>(&text) {
        Ok(parsed) => judge(&parsed),
        Err(error) => vec![format!("{path} cannot be parsed: {error}")],
    }
}

#[must_use]
pub fn runner(root: &Path) -> Vec<String> {
    judged(root, RUNNER, |parsed| {
        let named = places(parsed, "test-threads", "").into_iter();
        named.map(|place| format!("{RUNNER}: {place}: {GLOBAL_THREADS}")).collect()
    })
}

fn flagged(parsed: &toml::Value) -> bool {
    let flags = parsed.get("build").and_then(|build| build.get("rustflags")).and_then(toml::Value::as_array);
    flags.is_some_and(|flags| flags.iter().map(toml::Value::as_str).eq(FLAGS.iter().copied().map(Some)))
}

#[must_use]
pub fn compiler(root: &Path) -> Vec<String> {
    judged(root, COMPILER, |parsed| {
        let elsewhere = places(parsed, "rustflags", "").into_iter().filter(|place| place != OWN_FLAGS);
        let own = (!flagged(parsed)).then(|| OWN_FLAGS.to_owned());
        own.into_iter().chain(elsewhere).map(|place| format!("{COMPILER}: {place}: {OTHER_FLAGS}")).collect()
    })
}
