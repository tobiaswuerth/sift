use serde_json::json;
use tempfile::tempdir;
use xtask::layers::{self, ORDER, Package, SUPPORT};

use crate::Tested;
use crate::fixture::{Member, workspace};

fn package(name: &str, needs: &[&str]) -> Package {
    let own = |names: &[&str]| names.iter().map(|need| (*need).to_owned()).collect();
    Package { name: name.to_owned(), needs: own(needs), borrowed: Vec::new() }
}

#[test]
fn a_crate_depends_only_on_lower_layers() {
    let sound = [
        package("sift-core", &["blake3"]),
        package("sift-store", &["sift-core"]),
        package("sift-cli", &["sift-core", "sift-search", "clap"]),
        package(SUPPORT, &["sift-sync"]),
        package("xtask", &["serde_json"]),
    ];
    assert_eq!(layers::faults(&sound), Vec::<String>::new());
    let order = [
        "core", "plan", "store", "index", "sched", "proto", "start", "tls", "reach", "convert", "model", "fetch",
        "infer", "encode", "agent", "sync", "search", "engine", "serve", "cli",
    ];
    assert_eq!(ORDER, order.map(|name| format!("sift-{name}")));
}

#[test]
fn a_dependency_upwards_sideways_on_itself_or_from_outside_the_order_is_named() {
    let unsound = [
        package("sift-core", &["sift-store"]),
        package("sift-store", &["sift-store", SUPPORT]),
        package("xtask", &["sift-core"]),
        package("sift-new", &[]),
        package(SUPPORT, &["sift-new"]),
        package("other", &["unknown"]),
    ];
    let rule = "a crate depends only on lower layers";
    let expected = [
        format!("sift-core must not depend on sift-store: {rule}"),
        format!("sift-store must not depend on sift-store: {rule}"),
        format!("sift-store must not depend on {SUPPORT}: {rule}"),
        format!("xtask must not depend on sift-core: {rule}"),
        format!("xtask must not depend on sift-core: {}", layers::TOOL_ALONE),
        "sift-new has no layer: give it a place in ORDER".to_owned(),
        format!("{SUPPORT} must not depend on sift-new: {rule}"),
    ];
    assert_eq!(layers::faults(&unsound), expected);
}

#[test]
fn cargo_metadata_is_read_into_packages_with_normal_and_other_dependencies() {
    let listed = json!({"packages": [
        {"name": "one", "dependencies": [{"name": "a", "kind": null}, {"name": "b", "kind": "dev"}, {"name": "c"}]},
        {"dependencies": 5},
    ]});
    let read = layers::read(&listed);
    let shown: Vec<(&str, &[String], &[String])> = read
        .iter()
        .map(|package| (package.name.as_str(), package.needs.as_slice(), package.borrowed.as_slice()))
        .collect();
    assert_eq!(shown, [("one", &["a".to_owned(), "c".to_owned()][..], &["b".to_owned()][..]), ("", &[][..], &[][..])]);
    assert_eq!(layers::read(&json!({})).len(), 0);
    assert_eq!(layers::read(&json!({"packages": "none"})).len(), 0);
}

#[test]
fn a_workspace_is_listed_by_cargo_with_its_dependencies() -> Tested {
    let folder = tempdir()?;
    let members = [
        Member { name: "sift-core", needs: &[], borrows: &[] },
        Member { name: "sift-store", needs: &["sift-core"], borrows: &["helper"] },
        Member { name: "helper", needs: &[], borrows: &[] },
    ];
    workspace(folder.path(), &members)?;
    let mut listed = layers::packages("cargo", folder.path())?;
    listed.sort_by(|one, other| one.name.cmp(&other.name));
    let shown: Vec<(&str, &[String], &[String])> = listed
        .iter()
        .map(|package| (package.name.as_str(), package.needs.as_slice(), package.borrowed.as_slice()))
        .collect();
    assert_eq!(
        shown,
        [
            ("helper", &[][..], &[][..]),
            ("sift-core", &[][..], &[][..]),
            ("sift-store", &["sift-core".to_owned()][..], &["helper".to_owned()][..]),
        ]
    );
    Ok(())
}

#[test]
fn a_program_that_is_missing_or_prints_no_metadata_is_an_error() -> Tested {
    let folder = tempdir()?;
    let missing = layers::packages("no-such-program-for-the-gate", folder.path()).map(|found| found.len());
    assert_eq!(missing.map_err(|error| error.kind()), Err(std::io::ErrorKind::NotFound));
    let failed = layers::packages("cargo", folder.path()).map(|found| found.len()).map_err(|error| error.to_string());
    assert!(failed.is_err_and(|said| said.starts_with("cargo metadata failed: error: could not find `Cargo.toml`")));
    Ok(())
}

#[test]
fn a_crates_tests_use_only_lower_layers_and_the_test_kit_which_may_use_any() {
    let borrowing = |name: &str, borrowed: &[&str]| layers::Package {
        name: name.to_owned(),
        needs: Vec::new(),
        borrowed: borrowed.iter().map(|one| (*one).to_owned()).collect(),
    };
    let packages = [
        borrowing("sift-store", &["sift-core", SUPPORT, "tempfile"]),
        borrowing("sift-core", &["sift-store", "sift-cli"]),
        borrowing(SUPPORT, &["sift-cli"]),
        borrowing("xtask", &["sift-core"]),
    ];
    let rule = "a crate's tests use only lower layers and the test kit";
    assert_eq!(
        layers::faults(&packages),
        [
            format!("sift-core must not test with sift-store: {rule}"),
            format!("sift-core must not test with sift-cli: {rule}"),
            format!("xtask must not test with sift-core: {rule}"),
            format!("xtask must not depend on sift-core: {}", layers::TOOL_ALONE),
        ]
    );
}

#[test]
fn the_gate_tool_takes_no_crate_of_the_product_and_not_the_test_kit_either() {
    let tool = |needs: &[&str], borrowed: &[&str]| Package {
        name: "xtask".to_owned(),
        needs: needs.iter().map(|one| (*one).to_owned()).collect(),
        borrowed: borrowed.iter().map(|one| (*one).to_owned()).collect(),
    };
    let alone = format!("xtask must not depend on {SUPPORT}: {}", layers::TOOL_ALONE);
    assert_eq!(layers::faults(&[tool(&[], &[SUPPORT])]), std::slice::from_ref(&alone));
    assert_eq!(layers::faults(&[tool(&[SUPPORT], &[])]).last(), Some(&alone));
    assert_eq!(layers::faults(&[tool(&["serde"], &["tempfile"])]), Vec::<String>::new());
}

#[test]
fn a_layer_that_is_no_crate_of_the_workspace_is_named_once_most_of_the_order_is_there() {
    let present = |count: usize| ORDER.iter().take(count).map(|name| package(name, &[])).collect::<Vec<_>>();
    assert_eq!(ORDER.len(), 20);
    assert_eq!(layers::faults(&present(20)), Vec::<String>::new());
    assert_eq!(layers::faults(&present(19)), [format!("sift-cli {}", layers::LAYER_GONE)]);
    assert_eq!(layers::faults(&present(11)).len(), 9);
    assert_eq!(layers::faults(&present(10)), Vec::<String>::new());
    assert_eq!(layers::faults(&present(2)), Vec::<String>::new());
}
