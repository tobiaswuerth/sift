use std::path::Path;

pub const RATCHET: &[&str] = &["xtask"];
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
    crate::structure::faults(root).into_iter().filter(|fault| concerns(fault, ratchet)).collect()
}

#[must_use]
pub fn selected(head: &[&str], ratchet: &[&str]) -> Vec<String> {
    let chosen = ratchet.iter().flat_map(|package| ["--package".to_owned(), name(package)]);
    head.iter().map(|word| (*word).to_owned()).chain(chosen).collect()
}
