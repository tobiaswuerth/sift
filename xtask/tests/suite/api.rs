use tempfile::tempdir;
use xtask::api::{self, CHANGED, UNRECORDED};

use crate::{Tested, failure, put, source};

const CODE: &str = "pub fn open() {}\nfn hidden() {}\npub(crate) fn inner() {}\npub struct Held {\n    pub name: String,\n    kept: u8,\n}\npub struct Pair(pub u8);\npub enum Kind {}\npub trait Act {\n    fn act(&self);\n}\npub type Alias = u8;\npub const MOST: u8 = 1;\npub static SHARED: u8 = 1;\npub mod inner;\nimpl Held {\n    pub fn new() -> Self { fn nested() {} Self }\n    fn private(&self) {}\n}\nimpl Act for Held {\n    fn act(&self) {}\n}\nimpl<T> Vec<T> {}\nimpl dyn Act {}\n";

fn parsed_of(files: &[(&str, &str)]) -> Vec<xtask::sources::Source> {
    files.iter().map(|(path, text)| source(path, text)).collect()
}

#[test]
fn the_public_names_of_a_crate_are_listed_with_their_module_and_kind() {
    let sources = parsed_of(&[
        ("crates/one/src/lib.rs", CODE),
        ("crates/one/src/deep/mod.rs", "pub fn down() {}"),
        ("crates/one/src/main.rs", "pub fn shown() {}"),
        ("crates/one/tests/suite/main.rs", "pub fn helper() {}"),
        ("xtask/src/lib.rs", "pub fn tool() {}"),
    ]);
    let trees = xtask::syntax::parse(&sources);
    let current = api::current(&trees.parsed);
    let one: Vec<&str> = current.get("crates/one").into_iter().flatten().map(String::as_str).collect();
    let expected = [
        "crate::Alias type",
        "crate::Held struct",
        "crate::Held.name field",
        "crate::Held::new fn",
        "crate::Kind enum",
        "crate::MOST const",
        "crate::Pair struct",
        "crate::SHARED static",
        "crate::Act trait",
        "crate::deep::down fn",
        "crate::inner mod",
        "crate::open fn",
        "crate::shown fn",
    ];
    let mut wanted: Vec<&str> = expected.to_vec();
    wanted.sort_unstable();
    assert_eq!(one, wanted);
    assert_eq!(current.len(), 1);
}

#[test]
fn a_recorded_interface_holds_until_a_name_is_added_or_removed_and_an_empty_one_needs_no_record() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let first = parsed_of(&[
        ("crates/one/src/lib.rs", "pub fn open() {}\npub fn close() {}"),
        ("crates/two/src/lib.rs", "fn quiet() {}"),
    ]);
    let trees = xtask::syntax::parse(&first);
    assert_eq!(api::faults(root, &trees.parsed), [format!("crates/one {UNRECORDED}")]);
    assert_eq!(api::record(root, &trees.parsed)?, 2);
    assert_eq!(std::fs::read_to_string(root.join("proof/api/one.txt"))?, "crate::close fn\ncrate::open fn\n");
    assert_eq!(api::faults(root, &trees.parsed), Vec::<String>::new());
    let changed =
        parsed_of(&[("crates/one/src/lib.rs", "pub fn open() {}\npub fn begin() {}"), ("crates/two/src/lib.rs", "")]);
    let later = xtask::syntax::parse(&changed);
    let expected =
        [format!("crates/one: + crate::begin fn: {CHANGED}"), format!("crates/one: - crate::close fn: {CHANGED}")];
    assert_eq!(api::faults(root, &later.parsed), expected);
    let blocked = tempdir()?;
    put(blocked.path(), "proof", "a file where the folder should be")?;
    let why = failure(std::fs::create_dir_all(blocked.path().join("proof/api")));
    assert_eq!(failure(api::record(blocked.path(), &later.parsed)), why);
    Ok(())
}
