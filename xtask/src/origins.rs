use serde_json::Value;

use crate::census::{Dependency, Origin};

pub const STRANGE: &str = "comes neither from this workspace nor from crates.io, so that no audit, licence or advisory is asked of it: name a release instead, and nothing under `[patch]`";
pub const FETCHES: &str = "by which it downloads or copies libraries: turn it off in the root Cargo.toml, `default-features = false` included";
pub const RENAMED: &str =
    "any more, which xtask/src/origins.rs refuses: read what downloads or copies libraries there now";

pub struct Fetching {
    pub package: &'static str,
    pub feature: &'static str,
}

pub const FETCHING: &[Fetching] = &[
    Fetching { package: "ort-sys", feature: "download-binaries" },
    Fetching { package: "ort-sys", feature: "copy-dylibs" },
    Fetching { package: "ort", feature: "fetch-models" },
];

#[must_use]
pub fn strangers(dependencies: &[Dependency]) -> Vec<String> {
    let strange = dependencies.iter().filter(|dependency| dependency.origin == Origin::Elsewhere);
    strange.map(|dependency| format!("{} {} {STRANGE}", dependency.name, dependency.version)).collect()
}

fn packages<'a>(graph: &'a Value, name: &str) -> Vec<&'a Value> {
    let listed = graph.get("packages").and_then(Value::as_array).into_iter().flatten();
    listed.filter(|package| package.get("name").is_some_and(|own| own == name)).collect()
}

fn resolved(graph: &Value, id: Option<&Value>, feature: &str) -> bool {
    let nodes = graph.get("resolve").and_then(|resolve| resolve.get("nodes")).and_then(Value::as_array);
    let own = nodes.into_iter().flatten().filter(|node| node.get("id") == id);
    let mut features = own.filter_map(|node| node.get("features")).filter_map(Value::as_array).flatten();
    features.any(|on| on == feature)
}

#[must_use]
pub fn fetching(graph: &Value) -> Vec<String> {
    let mut found = Vec::new();
    for Fetching { package, feature } in FETCHING {
        for held in packages(graph, package) {
            if held.get("features").is_none_or(|known| known.get(feature).is_none()) {
                found.push(format!("{package} has no feature `{feature}` {RENAMED}"));
            }
            if resolved(graph, held.get("id"), feature) {
                found.push(format!("{package} is built with its feature `{feature}`, {FETCHES}"));
            }
        }
    }
    found
}
