use std::path::Path;

use serde_json::Value;

use crate::children;
use crate::waits::{ANSWER, answered};

pub const ORDER: &[&str] = &[
    "sift-core",
    "sift-plan",
    "sift-store",
    "sift-index",
    "sift-sched",
    "sift-proto",
    "sift-start",
    "sift-tls",
    "sift-reach",
    "sift-convert",
    "sift-model",
    "sift-fetch",
    "sift-infer",
    "sift-encode",
    "sift-agent",
    "sift-sync",
    "sift-search",
    "sift-engine",
    "sift-serve",
    "sift-cli",
];
pub const SUPPORT: &str = "sift-testkit";
const TOOL_PACKAGE: &str = "xtask";
pub const LAYER_GONE: &str = "stands in ORDER and is no crate of the workspace: take it out of the list";
pub const TOOL_ALONE: &str = "the gate tool depends on no crate of the product, the test kit included, so that it \
                              can test itself while the product does not build";

pub struct Package {
    pub name: String,
    pub needs: Vec<String>,
    pub borrowed: Vec<String>,
}

fn need_faults(package: &Package, own: Option<usize>) -> Vec<String> {
    let mut found = Vec::new();
    for need in package.needs.iter().filter(|need| need.starts_with("sift-")) {
        let allowed = match (own, place(need)) {
            (Some(own), Some(below)) => below < own,
            (None, Some(_)) => package.name == SUPPORT,
            _ => false,
        };
        if !allowed {
            let rule = "a crate depends only on lower layers";
            found.push(format!("{} must not depend on {need}: {rule}", package.name));
        }
    }
    found
}

fn borrowed_faults(package: &Package, own: Option<usize>) -> Vec<String> {
    let mut found = Vec::new();
    for borrowed in package.borrowed.iter().filter(|need| need.starts_with("sift-") && *need != SUPPORT) {
        let lower = matches!((own, place(borrowed)), (Some(own), Some(below)) if below < own);
        if !lower && package.name != SUPPORT {
            let rule = "a crate's tests use only lower layers and the test kit";
            found.push(format!("{} must not test with {borrowed}: {rule}", package.name));
        }
    }
    found
}

#[must_use]
pub fn faults(packages: &[Package]) -> Vec<String> {
    let mut found = Vec::new();
    for package in packages {
        let own = place(&package.name);
        if own.is_none() && package.name.starts_with("sift-") && package.name != SUPPORT {
            found.push(format!("{} has no layer: give it a place in ORDER", package.name));
        }
        found.extend(need_faults(package, own));
        found.extend(borrowed_faults(package, own));
        found.extend(tool_faults(package));
    }
    let held = |layer: &&&str| packages.iter().any(|package| package.name == **layer);
    if ORDER.iter().filter(held).count() > ORDER.len().saturating_div(2) {
        let gone = ORDER.iter().filter(|layer| !held(layer));
        found.extend(gone.map(|layer| format!("{layer} {LAYER_GONE}")));
    }
    found
}

fn tool_faults(package: &Package) -> Vec<String> {
    let product = package.needs.iter().chain(&package.borrowed).filter(|need| need.starts_with("sift-"));
    let named = product.filter(|_| package.name == TOOL_PACKAGE);
    named.map(|need| format!("{} must not depend on {need}: {TOOL_ALONE}", package.name)).collect()
}

fn place(name: &str) -> Option<usize> {
    ORDER.iter().position(|layer| *layer == name)
}

pub fn packages(program: &str, root: &Path) -> std::io::Result<Vec<Package>> {
    let mut command = children::program(program);
    command.args(["metadata", "--format-version", "1", "--no-deps", "--locked"]).current_dir(root);
    let output = answered(&mut command, ANSWER)?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(std::io::Error::other(format!("{program} metadata failed: {said}")));
    }
    let listed = serde_json::from_slice(&output.stdout)?;
    Ok(read(&listed))
}

#[must_use]
pub fn read(listed: &Value) -> Vec<Package> {
    let packages = listed.get("packages").and_then(Value::as_array).into_iter().flatten();
    let read = |package: &Value| Package {
        name: text(package, "name"),
        needs: needs(package, Kind::Normal),
        borrowed: needs(package, Kind::Other),
    };
    packages.map(read).collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Normal,
    Other,
}

fn needs(package: &Value, kind: Kind) -> Vec<String> {
    let listed = package.get("dependencies").and_then(Value::as_array).into_iter().flatten();
    let normal = |need: &&Value| need.get("kind").is_none_or(Value::is_null);
    let chosen = listed.filter(|need| normal(need) == (kind == Kind::Normal));
    chosen.map(|need| text(need, "name")).collect()
}

fn text(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}
