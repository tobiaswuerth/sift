use std::collections::BTreeSet;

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
        "crate impl Act for Held",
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

fn recorded(code: &str) -> BTreeSet<String> {
    let sources = [source("crates/one/src/lib.rs", code)];
    let trees = xtask::syntax::parse(&sources);
    api::current(&trees.parsed).remove("crates/one").unwrap_or_default()
}

#[test]
fn a_changed_signature_field_type_variant_trait_item_or_reexport_changes_the_interface() {
    let before = "pub fn open(name: &str) -> Result<u8, Fault> {}\npub struct Held {\n    pub size: u8,\n}\npub enum Kind {\n    One,\n}\npub trait Act {\n    fn act(&self);\n}\npub trait Bounded<T: Copy>: Send {\n    const MOST: u8;\n    type Out: Clone;\n}";
    let after = "pub fn open(name: &str, strict: bool) -> Option<String> {}\npub struct Held {\n    pub size: u16,\n}\npub enum Kind {\n    One,\n    Two(u8),\n}\npub trait Act {\n    fn act(&self);\n    fn again(&self);\n}\npub trait Bounded<T: Copy>: Send {\n    const MOST: u8;\n    type Out: Clone;\n}\npub use sift_core::base as store_base;";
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

const PROMISING: &str = "#[derive(Clone, Debug)]
#[repr(u8)]
#[non_exhaustive]
pub enum Kind {
    One,
}
#[derive(Clone)]
#[must_use]
pub struct Held<T> {
    #[serde(default)]
    kept: T,
    pub shown: u8,
}
pub type Alias<T> = Vec<T>;
pub trait Told {
    fn told(&self) -> u8;
    fn again(&self) -> u8 {
        1
    }
}
impl<T: Send> Held<T> {
    pub fn open(&self) {}
}
impl<T> Iterator for Held<T> {
    type Item = u8;
    fn next(&mut self) -> Option<u8> {
        None
    }
}
impl From<Kind> for String {
    fn from(_: Kind) -> Self {
        Self::new()
    }
}
impl<T: Copy> Held<T> {
    fn quiet(&self) {}
}
pub const MOST: u8 = 1;
";

#[test]
fn an_implementation_a_derive_a_bound_or_a_default_that_goes_away_changes_the_interface() {
    let before = recorded(PROMISING);
    let cases = [
        ("Clone, Debug", "Clone", "crate::Kind # [derive (Clone , Debug)]"),
        ("#[repr(u8)]\n", "", "crate::Kind # [repr (u8)]"),
        ("#[non_exhaustive]\n", "", "crate::Kind # [non_exhaustive]"),
        ("#[derive(Clone)]\n", "", "crate::Held # [derive (Clone)]"),
        ("    #[serde(default)]\n", "", "crate::Held.kept # [serde (default)]"),
        (" -> u8 {\n        1\n    }", " -> u8;", "crate::Told::again default"),
        ("impl<T: Send> Held", "impl<T> Held", "crate::Held impl < T : Send >"),
        ("type Item = u8;", "type Item = u16;", "crate impl < T > Iterator for Held < T > type Item = u8 ;"),
        ("impl From<Kind> for String", "impl String", "crate impl From < Kind > for String"),
    ];
    for (was, now, gone) in cases {
        let after = recorded(&PROMISING.replacen(was, now, 1));
        assert_eq!(before.difference(&after).collect::<Vec<_>>(), [gone], "{was}");
    }
}

#[test]
fn a_where_clause_is_part_of_the_type_the_trait_or_the_implementation_it_stands_on() {
    let before = recorded(PROMISING);
    let cases = [
        ("Held<T> {\n    #", "Held<T> where T: Copy {\n    #", "crate::Held struct < T > where T : Copy"),
        ("pub enum Kind {", "pub enum Kind where u8: Copy {", "crate::Kind enum where u8 : Copy {One}"),
        ("Alias<T> =", "Alias<T> where T: Copy =", "crate::Alias type < T > where T : Copy = Vec < T >"),
        ("pub trait Told {", "pub trait Told where Self: Send {", "crate::Told trait where Self : Send"),
        ("impl<T: Send> Held<T> {", "impl<T> Held<T> where T: Send {", "crate::Held impl < T > where T : Send"),
        (
            "Iterator for Held<T> {",
            "Iterator for Held<T> where T: Copy {",
            "crate impl < T > Iterator for Held < T > where T : Copy type Item = u8 ;",
        ),
    ];
    for (was, now, fresh) in cases {
        let after = recorded(&PROMISING.replacen(was, now, 1));
        assert_eq!(after.difference(&before).collect::<Vec<_>>(), [fresh], "{was}");
    }
}

#[test]
fn what_only_the_crate_sees_and_the_value_of_a_constant_are_no_part_of_the_interface() {
    let before = recorded(PROMISING);
    let private = "#[derive(Clone)]
struct Quiet {
    #[serde(default)]
    kept: u8,
}
pub(crate) enum Inner {}
trait Whisper {}
impl Told for Quiet {}
impl Told for Inner {}
impl Whisper for Kind {}
impl Quiet {
    fn kept(&self) {}
}
";
    assert_eq!(recorded(&format!("{PROMISING}{private}")), before);
    assert_eq!(recorded(&PROMISING.replace("MOST: u8 = 1", "MOST: u8 = 2")), before);
    assert_eq!(recorded(&PROMISING.replace("impl<T: Copy> Held", "impl<T: Send> Held")), before);
    assert_eq!(recorded(&PROMISING.replace("#[must_use]\n", "")), before);
}

#[test]
fn a_record_of_a_crate_that_is_gone_is_named_and_goes_with_the_next_recording() -> Tested {
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let sources = parsed_of(&[("crates/one/src/lib.rs", "pub fn open() {}")]);
    let trees = xtask::syntax::parse(&sources);
    assert_eq!(api::faults(root, &trees.parsed), [format!("crates/one {}", api::UNRECORDED)]);
    api::record(root, &trees.parsed)?;
    put(root, "proof/api/gone.txt", "crate::old fn old ()\n")?;
    assert_eq!(api::faults(root, &trees.parsed), [format!("proof/api/gone.txt {}", api::LEFT_BEHIND)]);
    api::record(root, &trees.parsed)?;
    assert_eq!((api::faults(root, &trees.parsed), root.join("proof/api/gone.txt").exists()), (Vec::new(), false));
    std::fs::remove_dir_all(root.join("proof/api"))?;
    put(root, "proof/api", "a file where the folder should be")?;
    let why = failure(std::fs::read_dir(root.join("proof/api")));
    let found = api::faults(root, &trees.parsed);
    assert_eq!(found.first(), Some(&format!("proof/api cannot be listed: {why}")));
    Ok(())
}

#[test]
fn what_stands_in_a_public_module_written_in_place_is_part_of_the_interface() {
    let code = "pub mod outer {\n    pub fn shown() {}\n    fn hidden() {}\n    pub mod deep {\n        pub const MOST: u8 = \
                1;\n    }\n    mod closed {\n        pub fn unseen() {}\n    }\n}\nmod shut {\n    pub fn unseen() {}\n}\n";
    let sources = parsed_of(&[("crates/one/src/lib.rs", code)]);
    let trees = xtask::syntax::parse(&sources);
    let current = api::current(&trees.parsed);
    let one: Vec<&str> = current.get("crates/one").into_iter().flatten().map(String::as_str).collect();
    let expected = [
        "crate::outer mod",
        "crate::outer::deep mod",
        "crate::outer::deep::MOST const u8",
        "crate::outer::shown fn shown ()",
    ];
    assert_eq!(one, expected);
}
