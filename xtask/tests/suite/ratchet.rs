use tempfile::tempdir;
use xtask::ratchet::{self, RATCHET};

use crate::Tested;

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
        "xtask",
    ];
    assert_eq!(RATCHET, held);
}

#[test]
fn a_fault_counts_when_it_names_a_ratcheted_package_or_no_package_at_all() {
    let ratcheted = ["crates/core", "xtask"];
    let counted = [
        "crates/core/src/a.rs:1: a fault",
        "crates/core: Held has 11 methods",
        "crates/core has the test programs a",
        "sift-core must not depend on sift-store",
        "xtask/src/a.rs:2: a fault",
        "cargo metadata could not be read: no cargo",
    ];
    let skipped = ["crates/store/src/a.rs:1: a fault", "crates/corey/src/a.rs:1: a fault", "sift-store depends on x"];
    assert!(counted.iter().all(|fault| ratchet::concerns(fault, &ratcheted)));
    assert!(!skipped.iter().any(|fault| ratchet::concerns(fault, &ratcheted)));
}

#[test]
fn the_ratchet_keeps_only_the_faults_it_concerns() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    crate::fixture::settings(folder.path())?;
    crate::put(folder.path(), "crates/one/src/lib.rs", "// said\n")?;
    crate::put(folder.path(), "crates/two/src/lib.rs", "// said\n")?;
    crate::put(folder.path(), "xtask/src/lib.rs", "")?;
    let faults = ratchet::faults(folder.path(), &["crates/one"]);
    let said = "comments are not written here: say it in a name, or in docs/";
    assert_eq!(faults.get(1), Some(&format!("crates/one/src/lib.rs:1: {said}")));
    assert_eq!(faults.len(), 2);
    Ok(())
}
