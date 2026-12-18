use std::path::Path;
use std::process::Command;

use serde_json::Value;

pub const ORDER: &[&str] = &[
    "sift-core",
    "sift-store",
    "sift-index",
    "sift-sched",
    "sift-proto",
    "sift-model",
    "sift-infer",
    "sift-encode",
    "sift-sync",
    "sift-search",
    "sift-engine",
    "sift-serve",
    "sift-cli",
];
pub const SUPPORT: &str = "sift-testkit";

pub struct Package {
    pub name: String,
    pub needs: Vec<String>,
}

#[must_use]
pub fn faults(packages: &[Package]) -> Vec<String> {
    let mut found = Vec::new();
    for package in packages {
        let own = place(&package.name);
        if own.is_none() && package.name.starts_with("sift-") && package.name != SUPPORT {
            found.push(format!("{} has no layer: give it a place in ORDER", package.name));
        }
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
    }
    found
}

fn place(name: &str) -> Option<usize> {
    ORDER.iter().position(|layer| *layer == name)
}

pub fn packages(program: &str, root: &Path) -> Result<Vec<Package>, String> {
    let mut command = Command::new(program);
    command.args(["metadata", "--format-version", "1", "--no-deps", "--locked"]).current_dir(root);
    let output = command.output().map_err(|error| format!("{program} metadata did not start: {error}"))?;
    let listed = serde_json::from_slice(&output.stdout);
    listed.map(|listed| read(&listed)).map_err(|error| format!("{program} metadata was unreadable: {error}"))
}

#[must_use]
pub fn read(listed: &Value) -> Vec<Package> {
    let packages = listed.get("packages").and_then(Value::as_array).into_iter().flatten();
    packages.map(|package| Package { name: text(package, "name"), needs: needs(package) }).collect()
}

fn needs(package: &Value) -> Vec<String> {
    let listed = package.get("dependencies").and_then(Value::as_array).into_iter().flatten();
    let normal = listed.filter(|need| need.get("kind").is_none_or(Value::is_null));
    normal.map(|need| text(need, "name")).collect()
}

fn text(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}
