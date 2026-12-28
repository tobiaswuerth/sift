use tempfile::tempdir;
use xtask::ratchet::{self, RATCHET};

use crate::Tested;
use crate::fixture::{Member, workspace};

#[test]
fn a_package_is_named_by_its_folder_and_its_cargo_name() {
    assert_eq!(ratchet::name("crates/core"), "sift-core");
    assert_eq!(ratchet::name("xtask"), "xtask");
    let held = [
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
    assert_eq!(RATCHET, held);
}

#[test]
fn the_ratchet_tells_every_fault_of_the_structure_and_each_member_that_it_does_not_list() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let member = |name| Member { name, needs: &[], borrows: &[] };
    workspace(root, &[member("sift-core"), member("sift-store")])?;
    crate::put(root, "crates/store/src/lib.rs", "// said\n")?;
    let structure = xtask::structure::faults(root, &xtask::structure::ALLOWLISTS);
    let said = "comments are not written here: say it in a name, or in docs/";
    assert!(structure.contains(&format!("crates/store/src/lib.rs:1: {said}")), "{structure:?}");
    let missing = "sift-store is a member of the workspace that the bar neither lints nor tests: add it to RATCHET in \
                   xtask/src/ratchet.rs";
    let with = |own: &[&str]| [structure.clone(), own.iter().map(|text| (*text).to_owned()).collect()].concat();
    assert_eq!(ratchet::faults(root, &["crates/core"]), with(&[missing]));
    assert_eq!(ratchet::faults(root, &["crates/core", "crates/store"]), with(&[]));
    Ok(())
}

#[test]
fn a_workspace_whose_members_cannot_be_listed_is_a_fault_of_its_own() -> Tested {
    let folder = tempdir()?;
    let why = crate::failure(xtask::layers::packages("cargo", folder.path()));
    assert!(why.starts_with("cargo metadata failed: "), "{why}");
    let unlisted = format!("the members of the workspace cannot be listed: {why}");
    assert_eq!(ratchet::faults(folder.path(), RATCHET).last(), Some(&unlisted));
    Ok(())
}

#[test]
fn the_ratchet_names_a_test_that_was_never_signed_and_the_structure_alone_does_not() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    workspace(root, &[Member { name: "sift-core", needs: &[], borrows: &[] }])?;
    crate::put(root, "crates/core/tests/suite/main.rs", "#[test]\nfn holds() {\n    assert_eq!(1, 1);\n}\n")?;
    let structure = xtask::structure::faults(root, &xtask::structure::ALLOWLISTS);
    let own: Vec<String> =
        ratchet::faults(root, &["crates/core"]).into_iter().filter(|fault| !structure.contains(fault)).collect();
    assert_eq!(own, xtask::structure::unsigned(root));
    assert_eq!(own.len(), 1);
    Ok(())
}
