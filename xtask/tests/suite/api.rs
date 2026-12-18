use tempfile::tempdir;
use xtask::api::{self, CHANGED, UNRECORDED};

use crate::{Tested, failure, put, source};

const CODE: &str = "pub fn open() {}\nfn hidden() {}\npub(crate) fn inner() {}\npub struct Held {\n    pub name: String,\n    kept: u8,\n}\npub struct Pair(pub u8);\npub enum Kind {}\npub trait Act {\n    fn act(&self);\n}\npub type Alias = u8;\npub const MOST: u8 = 1;\npub static SHARED: u8 = 1;\npub mod inner;\nimpl Held {\n    pub fn new() -> Self { fn nested() {} Self }\n    fn private(&self) {}\n    pub const LIMIT: u8 = 1;\n}\nstruct Hidden;\ntrait Quiet {}\npub trait Made {\n    made!();\n}\nimpl Act for Held {\n    fn act(&self) {}\n}\nimpl<T> Vec<T> {}\nimpl dyn Act {}\n";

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
        "crate::Alias type = u8",
        "crate::Held struct",
        "crate::Held.name field String",
        "crate::Held::LIMIT const u8",
        "crate::Held::new fn new () -> Self",
        "crate::Kind enum {}",
        "crate::Made trait",
        "crate::Made::item made ! () ;",
        "crate::MOST const u8",
        "crate::Pair struct",
        "crate::Pair.0 field u8",
        "crate::SHARED static u8",
        "crate::Act trait",
        "crate::Act::act fn act (& self)",
        "crate::deep::down fn down ()",
        "crate::inner mod",
        "crate::open fn open ()",
        "crate::shown fn shown ()",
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
    assert_eq!(
        std::fs::read_to_string(root.join("proof/api/one.txt"))?,
        "crate::close fn close ()\ncrate::open fn open ()\n"
    );
    assert_eq!(api::faults(root, &trees.parsed), Vec::<String>::new());
    let changed =
        parsed_of(&[("crates/one/src/lib.rs", "pub fn open() {}\npub fn begin() {}"), ("crates/two/src/lib.rs", "")]);
    let later = xtask::syntax::parse(&changed);
    let expected = [
        format!("crates/one: + crate::begin fn begin (): {CHANGED}"),
        format!("crates/one: - crate::close fn close (): {CHANGED}"),
    ];
    assert_eq!(api::faults(root, &later.parsed), expected);
    let blocked = tempdir()?;
    put(blocked.path(), "proof", "a file where the folder should be")?;
    let why = failure(std::fs::create_dir_all(blocked.path().join("proof/api")));
    assert_eq!(failure(api::record(blocked.path(), &later.parsed)), why);
    Ok(())
}

#[test]
fn a_changed_signature_field_type_variant_trait_item_or_reexport_changes_the_interface() {
    let before = "pub fn open(name: &str) -> Result<u8, Fault> {}\npub struct Held {\n    pub size: u8,\n}\npub enum Kind {\n    One,\n}\npub trait Act {\n    fn act(&self);\n}\npub trait Bounded<T: Copy>: Send {\n    const MOST: u8;\n    type Out: Clone;\n}";
    let after = "pub fn open(name: &str, strict: bool) -> Option<String> {}\npub struct Held {\n    pub size: u16,\n}\npub enum Kind {\n    One,\n    Two(u8),\n}\npub trait Act {\n    fn act(&self);\n    fn again(&self);\n}\npub trait Bounded<T: Copy>: Send {\n    const MOST: u8;\n    type Out: Clone;\n}\npub use sift_core::base as store_base;";
    let recorded = |code: &str| {
        let sources = [source("crates/one/src/lib.rs", code)];
        let trees = xtask::syntax::parse(&sources);
        api::current(&trees.parsed).remove("crates/one").unwrap_or_default()
    };
    let (old, new) = (recorded(before), recorded(after));
    let added: Vec<&String> = new.difference(&old).collect();
    let removed: Vec<&String> = old.difference(&new).collect();
    assert_eq!(
        added,
        [
            "crate use sift_core :: base as store_base",
            "crate::Act::again fn again (& self)",
            "crate::Held.size field u16",
            "crate::Kind enum {One, Two (u8)}",
            "crate::open fn open (name : & str , strict : bool) -> Option < String >",
        ]
    );
    assert_eq!(
        removed,
        [
            "crate::Held.size field u8",
            "crate::Kind enum {One}",
            "crate::open fn open (name : & str) -> Result < u8 , Fault >",
        ]
    );
    assert!(old.contains("crate::Bounded trait < T : Copy > : Send"));
    assert!(old.contains("crate::Bounded::MOST const u8") && old.contains("crate::Bounded::Out type Clone"));
}
