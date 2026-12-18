use tempfile::tempdir;
use xtask::manifests::{self, FIXED, LINTED, SHARED};

use crate::{Tested, failure, put};

const CLEAN: &str = "[package]\nname = \"sift-one\"\nversion.workspace = true\n\n[dependencies]\nsift-core = { workspace = true }\nserde = { workspace = true, features = [\"derive\"] }\n\n[target.'cfg(windows)'.dependencies]\nwindows-sys = { workspace = true }\n\n[dev-dependencies]\ntempfile = { workspace = true }\n\n[[bin]]\nname = \"one\"\npath = \"src/main.rs\"\n\n[lints]\nworkspace = true\n";

#[test]
fn a_manifest_that_names_shared_dependencies_and_takes_the_lints_whole_is_clean() -> Tested {
    let folder = tempdir()?;
    put(folder.path(), "crates/one/Cargo.toml", CLEAN)?;
    put(folder.path(), "crates/notes/readme.md", "no manifest here")?;
    put(folder.path(), "crates/loose.txt", "a file among the crates")?;
    assert_eq!(manifests::faults(folder.path())?, Vec::<String>::new());
    Ok(())
}

#[test]
fn versions_other_lints_and_changes_to_how_a_crate_is_built_are_named() -> Tested {
    let folder = tempdir()?;
    let manifest = "[package]\nname = \"sift-one\"\nbuild = \"build.rs\"\nautotests = false\n\n[dependencies]\nserde = \"1\"\nsift-core = { path = \"../core\" }\n\n[[test]]\nname = \"extra\"\nharness = false\n\n[lints]\nworkspace = true\nrust.unsafe_code = \"allow\"\n\n[lints.clippy]\nall = \"allow\"\n";
    put(folder.path(), "crates/one/Cargo.toml", manifest)?;
    put(folder.path(), "crates/two/Cargo.toml", "[package]\nname = \"sift-two\"\n")?;
    let one = "crates/one/Cargo.toml";
    let expected = [
        format!("{one}:3: build: {FIXED}"),
        format!("{one}:4: autotests: {FIXED}"),
        format!("{one}:7: serde: {SHARED}"),
        format!("{one}:8: sift-core: {SHARED}"),
        format!("{one}:10: [[test]]: {FIXED}"),
        format!("{one}:12: harness: {FIXED}"),
        format!("{one}:16: rust.unsafe_code = \"allow\": {LINTED}"),
        format!("{one}:18: [lints.clippy]: {FIXED}"),
        format!("crates/two/Cargo.toml: {LINTED}"),
    ];
    assert_eq!(manifests::faults(folder.path())?, expected);
    Ok(())
}

#[test]
fn a_workspace_without_crates_has_no_manifest_to_check_and_an_unreadable_one_is_an_error() -> Tested {
    let folder = tempdir()?;
    assert_eq!(manifests::faults(folder.path())?, Vec::<String>::new());
    put(folder.path(), "crates", "a file where the folder should be")?;
    assert_eq!(manifests::faults(folder.path())?, Vec::<String>::new());
    let other = tempdir()?;
    std::fs::create_dir_all(other.path().join("crates/one"))?;
    std::fs::write(other.path().join("crates/one/Cargo.toml"), [0xff, 0xfe, 0x00])?;
    let why = failure(std::fs::read_to_string(other.path().join("crates/one/Cargo.toml")));
    assert_eq!(failure(manifests::faults(other.path())), why);
    put(other.path(), "crates/one/src/lib.rs", "")?;
    put(other.path(), "xtask/src/lib.rs", "")?;
    let structured = xtask::structure::faults(other.path());
    assert_eq!(structured.get(1), Some(&format!("the crates' manifests cannot be read: {why}")));
    Ok(())
}
