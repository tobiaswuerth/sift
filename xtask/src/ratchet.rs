use std::path::Path;

use crate::{layers, structure};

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
    "crates/plan",
    "crates/agent",
    "xtask",
];

#[must_use]
pub fn name(package: &str) -> String {
    package.strip_prefix("crates/").map_or_else(|| package.to_owned(), |inner| format!("sift-{inner}"))
}

fn unlisted(member: &str) -> String {
    format!(
        "{member} is a member of the workspace that the bar neither lints nor tests: add it to RATCHET in \
         xtask/src/ratchet.rs"
    )
}

#[must_use]
pub fn faults(root: &Path, ratchet: &[&str]) -> Vec<String> {
    let mut found = structure::faults(root, &structure::ALLOWLISTS);
    found.extend(structure::unsigned(root));
    let listed: Vec<String> = ratchet.iter().map(|package| name(package)).collect();
    match layers::packages("cargo", root) {
        Ok(members) => {
            let missing = members.iter().filter(|member| !listed.contains(&member.name));
            found.extend(missing.map(|member| unlisted(&member.name)));
        }
        Err(error) => found.push(format!("the members of the workspace cannot be listed: {error}")),
    }
    found
}
