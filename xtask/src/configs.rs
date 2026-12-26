use std::fs;
use std::path::Path;

use crate::children::{FLAGS, FROM_SOURCE, OWN_CRYPTOGRAPHY};
use crate::files::{present, walked};

pub const SHADOW: &str = "a configuration beside the gate's own changes how a check runs: remove it";
pub const SILENCED: &str = "a secret scan is met, not silenced: remove the marker and the secret";
pub const GLOBAL_THREADS: &str = "a global test-threads is refused: give heavy tests a test-group with max-threads";
pub const OTHER_FLAGS: &str = "the one compiler flag is `--cfg mail_parser_checked_str`, by which the mail library checks \
                               every text it hands out; any other changes how a check runs: keep exactly that one";
pub const OTHER_SETTING: &str = "changes what cargo runs or how it builds: remove it, or the reviewer adds it to the \
                                 settings that xtask/src/configs.rs knows";
pub const NEEDED: &str = "the gate's settings for the compiler and the tests stand there: put the file back";
pub(crate) const RUNNER: &str = ".config/nextest.toml";
const COMPILER: &str = ".cargo/config.toml";
const OWN_FLAGS: &str = "build.rustflags";
const OWN_LIBRARY: &str = "env.AWS_LC_SYS_USE_SYSTEM";
const OWN_HOME: &str = "env.SIFT4_HOME";
const TESTS_HOME: &str = "SIFT4_HOME";
pub const GUARD_HOME: &str = "target/guard-home";
pub const OTHER_HOME: &str = "the tests' home is the folder of the checkout that the gate watches: keep `SIFT4_HOME = \
                              { value = \"target/guard-home\", force = true, relative = true }` under `[env]`";
const OWN_SETTINGS: &[&str] = &["alias.xtask", OWN_FLAGS, OWN_LIBRARY, OWN_HOME];
pub const MACHINES_LIBRARY: &str = "the cryptography is built from the sources its crate brings and never taken from the \
                                 machine: keep `AWS_LC_SYS_USE_SYSTEM = { value = \"0\", force = true }` under `[env]`";
const GATED: &[&str] = &[
    "clippy.toml",
    ".clippy.toml",
    "rustfmt.toml",
    ".rustfmt.toml",
    "deny.toml",
    ".gitleaks.toml",
    ".gitleaksignore",
    ".gitattributes",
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
    ".gitattributes",
    "rust-toolchain.toml",
    COMPILER,
    RUNNER,
];
const MARKER: &str = concat!("gitleaks", ":allow");

fn shadowing(path: &str) -> bool {
    let lowered = path.to_ascii_lowercase();
    let mut parts = lowered.split('/');
    let name = parts.next_back().unwrap_or_default();
    let foldered = parts.any(|part| CONFIG_FOLDERS.contains(&part));
    (GATED.contains(&name) || foldered) && !OWN.contains(&path)
}

#[must_use]
pub fn faults(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    match walked(root, "") {
        Ok(all) => {
            let shadows = all.into_iter().filter(|path| shadowing(path));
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
    for path in listed.into_iter().filter(|path| root.join(path).is_file()) {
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

fn leaves(value: &toml::Value, at: &str) -> Vec<String> {
    let toml::Value::Table(table) = value else { return vec![at.to_owned()] };
    let inner = table.iter().flat_map(|(name, held)| {
        let place = if at.is_empty() { name.clone() } else { format!("{at}.{name}") };
        leaves(held, &place)
    });
    inner.collect()
}

fn named(place: &str, key: &str) -> bool {
    place.rsplit('.').next() == Some(key)
}

fn judged(root: &Path, path: &str, judge: impl Fn(&toml::Value) -> Vec<String>) -> Vec<String> {
    let text = match fs::read_to_string(root.join(path)) {
        Ok(text) => text,
        Err(error) => return vec![format!("{path} cannot be read: {error}: {NEEDED}")],
    };
    match toml::from_str::<toml::Value>(&text) {
        Ok(parsed) => judge(&parsed),
        Err(error) => vec![format!("{path} cannot be parsed: {error}")],
    }
}

#[must_use]
pub fn runner(root: &Path) -> Vec<String> {
    judged(root, RUNNER, |parsed| {
        let global = leaves(parsed, "").into_iter().filter(|place| named(place, "test-threads"));
        global.map(|place| format!("{RUNNER}: {place}: {GLOBAL_THREADS}")).collect()
    })
}

fn flagged(parsed: &toml::Value) -> bool {
    let flags = parsed.get("build").and_then(|build| build.get("rustflags")).and_then(toml::Value::as_array);
    flags.is_some_and(|flags| flags.iter().map(toml::Value::as_str).eq(FLAGS.iter().copied().map(Some)))
}

fn set(parsed: &toml::Value, name: &str, value: &str, switches: &[&str]) -> bool {
    let Some(held) = parsed.get("env").and_then(|env| env.get(name)).and_then(toml::Value::as_table) else {
        return false;
    };
    let on = |switch: &&str| held.get(*switch).and_then(toml::Value::as_bool) == Some(true);
    let whole = held.len() == switches.len().saturating_add(1);
    whole && held.get("value").and_then(toml::Value::as_str) == Some(value) && switches.iter().all(on)
}

fn from_source(parsed: &toml::Value) -> bool {
    set(parsed, OWN_CRYPTOGRAPHY, FROM_SOURCE, &["force"])
}

fn owned(place: &str) -> bool {
    OWN_SETTINGS.iter().any(|own| place.strip_prefix(own).is_some_and(|rest| rest.is_empty() || rest.starts_with('.')))
}

#[must_use]
pub fn compiler(root: &Path) -> Vec<String> {
    judged(root, COMPILER, |parsed| {
        let own = (!flagged(parsed)).then(|| format!("{COMPILER}: {OWN_FLAGS}: {OTHER_FLAGS}"));
        let library = (!from_source(parsed)).then(|| format!("{COMPILER}: {OWN_LIBRARY}: {MACHINES_LIBRARY}"));
        let home = (!set(parsed, TESTS_HOME, GUARD_HOME, &["force", "relative"]))
            .then(|| format!("{COMPILER}: {OWN_HOME}: {OTHER_HOME}"));
        let strange = leaves(parsed, "").into_iter().filter(|place| !owned(place)).map(|place| {
            let why = if named(&place, "rustflags") { OTHER_FLAGS } else { OTHER_SETTING };
            format!("{COMPILER}: {place}: {why}")
        });
        own.into_iter().chain(library).chain(home).chain(strange).collect()
    })
}
