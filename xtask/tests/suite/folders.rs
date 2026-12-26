use xtask::folders::{self, LONE, MOD_FILE};
use xtask::sources::Source;

fn sources(paths: &[&str]) -> Vec<Source> {
    paths.iter().map(|path| Source { path: (*path).to_owned(), lines: Vec::new() }).collect()
}

#[test]
fn a_module_root_inside_its_folder_and_a_folder_of_one_module_are_named() {
    let found = folders::faults(&sources(&[
        "crates/one/src/lib.rs",
        "crates/one/src/a.rs",
        "crates/one/src/a/first.rs",
        "crates/one/src/a/second.rs",
        "crates/one/src/b.rs",
        "crates/one/src/b/only.rs",
        "crates/one/src/c/mod.rs",
        "crates/one/src/c/first.rs",
        "crates/one/src/c/second.rs",
        "crates/one/src/d.rs",
        "crates/one/src/d/deep.rs",
        "crates/one/src/d/deep/first.rs",
        "crates/one/src/d/deep/second.rs",
        "crates/one/src/e/mod.rs",
        "crates/one/tests/suite/main.rs",
        "crates/one/tests/suite/lone/only.rs",
        "crates/one/tests/suite/deep/mod.rs",
        "crates/one/tests/suite/deep/first.rs",
        "crates/one/tests/suite/deep/second.rs",
        "crates/one/tests/data/only.rs",
        "xtask/src/lib.rs",
        "xtask/src/f/only.rs",
        "notes/src/g/only.rs",
    ]));
    let expected = [
        format!("crates/one/src/c/mod.rs: {MOD_FILE}"),
        format!("crates/one/src/e/mod.rs: {MOD_FILE}"),
        format!("crates/one/tests/suite/deep/mod.rs: {MOD_FILE}"),
        format!("crates/one/src/b: {LONE}"),
        format!("crates/one/src/d: {LONE}"),
        format!("crates/one/tests/suite/lone: {LONE}"),
        format!("xtask/src/f: {LONE}"),
    ];
    assert_eq!(found, expected);
}

#[test]
fn folders_that_group_two_modules_or_more_are_fine() {
    let found = folders::faults(&sources(&[
        "crates/one/src/main.rs",
        "crates/one/src/a.rs",
        "crates/one/src/a/first.rs",
        "crates/one/src/a/second.rs",
        "crates/one/src/a/second/third.rs",
        "crates/one/src/a/second/fourth.rs",
    ]));
    assert_eq!(found, Vec::<String>::new());
}
