use std::path::Path;

use crate::structure;

pub const RATCHET: &[&str] = &[
    "crates/core",
    "crates/proto",
    "crates/sched",
    "crates/store",
    "crates/index",
    "crates/sync",
    "crates/search",
    "crates/model",
    "crates/encode",
    "crates/infer",
    "crates/engine",
    "crates/serve",
    "crates/start",
    "crates/convert",
    "crates/cli",
    "crates/testkit",
    "crates/tls",
    "crates/fetch",
    "crates/reach",
    "xtask",
];
const NAMED: &[&str] = &["crates/", "xtask", "sift-"];

#[must_use]
pub fn name(package: &str) -> String {
    package.strip_prefix("crates/").map_or_else(|| package.to_owned(), |inner| format!("sift-{inner}"))
}

fn about(fault: &str, package: &str) -> bool {
    let name = name(package);
    [format!("{package}/"), format!("{package}:"), format!("{package} "), format!("{name} ")]
        .iter()
        .any(|start| fault.starts_with(start.as_str()))
}

#[must_use]
pub fn concerns(fault: &str, ratchet: &[&str]) -> bool {
    let general = !NAMED.iter().any(|start| fault.starts_with(start));
    general || ratchet.iter().any(|package| about(fault, package))
}

#[must_use]
pub fn faults(root: &Path, ratchet: &[&str]) -> Vec<String> {
    structure::faults(root, &structure::ALLOWLISTS).into_iter().filter(|fault| concerns(fault, ratchet)).collect()
}
