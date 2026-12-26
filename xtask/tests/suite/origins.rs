use serde_json::{Value, json};
use xtask::census::dependencies;
use xtask::origins::{FETCHES, FETCHING, RENAMED, STRANGE, fetching, strangers};

fn resolved(package: &str, features: &[&str], known: &[&str]) -> Value {
    let table: serde_json::Map<String, Value> = known.iter().map(|name| ((*name).to_owned(), json!([]))).collect();
    json!({
        "packages": [{ "name": package, "id": "made-up", "features": table }],
        "resolve": { "nodes": [{ "id": "made-up", "features": features }] },
    })
}

#[test]
fn a_feature_that_fetches_a_library_is_refused_wherever_it_was_turned_on() {
    for refused in FETCHING {
        let own = FETCHING.iter().filter(|other| other.package == refused.package);
        let known: Vec<&str> = own.map(|other| other.feature).collect();
        assert_eq!(fetching(&resolved(refused.package, &["std"], &known)), Vec::<String>::new());
        assert_eq!(
            fetching(&resolved(refused.package, &["std", refused.feature], &known)),
            [format!("{} is built with its feature `{}`, {FETCHES}", refused.package, refused.feature)]
        );
        let rest: Vec<&str> = known.into_iter().filter(|name| *name != refused.feature).collect();
        assert_eq!(
            fetching(&resolved(refused.package, &["std"], &rest)),
            [format!("{} has no feature `{}` {RENAMED}", refused.package, refused.feature)]
        );
    }
    let refused: Vec<String> =
        FETCHING.iter().map(|refused| format!("{}/{}", refused.package, refused.feature)).collect();
    assert_eq!(refused, ["ort-sys/download-binaries", "ort-sys/copy-dylibs", "ort/fetch-models"]);
}

#[test]
fn a_feature_of_the_same_name_in_another_crate_is_no_fault() {
    let mut graph = resolved("ort", &["std"], &["std", "fetch-models"]);
    let other = json!({ "id": "another", "features": ["fetch-models"] });
    if let Some(nodes) = graph.pointer_mut("/resolve/nodes").and_then(Value::as_array_mut) {
        nodes.push(other);
    }
    assert_eq!(graph.pointer("/resolve/nodes/1/id"), Some(&json!("another")));
    assert_eq!(fetching(&graph), Vec::<String>::new());
}

#[test]
fn a_crate_that_is_no_member_and_does_not_come_from_the_registry_is_a_stranger() {
    let registry = "registry+https://github.com/rust-lang/crates.io-index";
    let package = |name: &str, source: Value| json!({ "name": name, "version": "1.0.0", "id": name, "source": source });
    let graph = json!({
        "workspace_members": ["own"],
        "packages": [
            package("own", Value::Null),
            package("released", json!(registry)),
            package("patched", Value::Null),
            package("fetched", json!("git+https://example.org/fetched")),
            package("mirrored", json!("registry+https://example.org/index")),
        ],
    });
    let of = |name: &str| format!("{name} 1.0.0 {STRANGE}");
    assert_eq!(strangers(&dependencies(&graph)), [of("patched"), of("fetched"), of("mirrored")]);
}
