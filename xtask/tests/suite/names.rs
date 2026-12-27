use xtask::names::{self, REFUSED, UNUSED};
use xtask::sources::Source;

use crate::{parsed_faults, source};

fn dead(sources: &[Source]) -> Vec<String> {
    parsed_faults(sources, names::faults)
}

fn unused(path: &str, line: usize, name: &str) -> String {
    format!("{path}:{line}: {name} {UNUSED}")
}

fn refused(path: &str, line: usize, name: &str) -> String {
    format!("{path}:{line}: {name} {REFUSED}")
}

#[test]
fn a_public_struct_nothing_uses_is_dead() {
    let sources = [source("crates/one/src/lib.rs", "pub struct Idle;")];
    assert_eq!(dead(&sources), [unused("crates/one/src/lib.rs", 1, "Idle")]);
}

#[test]
fn a_public_name_nothing_uses_is_dead() {
    let lib = "crates/one/src/lib.rs";
    let kit = "crates/testkit/src/lib.rs";
    let sources = [
        source(
            lib,
            "pub fn used() {}\npub const fn unused() {}\npub struct Kept;\nimpl Kept {\n    pub fn method_unused(&self) {}\n    pub const LIMIT: u8 = 1;\n}\npub(crate) fn inner() {}\nfn private() {}\npub mod name;",
        ),
        source("crates/one/src/user.rs", "fn caller() { used(); let kept = Kept; }"),
        source("crates/one/tests/all.rs", "fn test() { unused(); helper(); }"),
        source(
            kit,
            "pub fn helper() {}\npub fn idle() {}\npub enum Shape {}\npub trait Idle {}\npub type Alias = u8;\npub static ONE: u8 = 1;\npub const TWO: u8 = 2;\npub fn é() {}",
        ),
    ];
    let expected = [
        unused(lib, 2, "unused"),
        unused(lib, 5, "method_unused"),
        unused(lib, 6, "LIMIT"),
        unused(kit, 2, "idle"),
        unused(kit, 3, "Shape"),
        unused(kit, 4, "Idle"),
        unused(kit, 5, "Alias"),
        unused(kit, 6, "ONE"),
        unused(kit, 7, "TWO"),
        unused(kit, 8, "é"),
    ];
    assert_eq!(dead(&sources), expected);
}

#[test]
fn a_name_used_by_the_test_kit_only_is_dead_for_the_product_but_alive_for_the_kit() {
    let sources = [
        source("crates/one/src/lib.rs", "pub fn shared() {}\npub fn twice() {}"),
        source("crates/testkit/src/lib.rs", "pub fn kit() { shared(); }"),
        source("crates/one/src/more.rs", "fn caller() { twice(); }"),
    ];
    assert_eq!(
        dead(&sources),
        [unused("crates/one/src/lib.rs", 1, "shared"), unused("crates/testkit/src/lib.rs", 1, "kit")]
    );
    assert_eq!(dead(&[]), Vec::<String>::new());
}

#[test]
fn a_bare_name_in_a_pattern_is_a_use_where_it_begins_with_a_capital_and_a_binding_where_it_does_not() {
    let lib = "crates/one/src/lib.rs";
    let consts = "pub const LIMIT: u8 = 1;\npub const FIRST: u8 = 2;\npub const LAST: u8 = 3;\npub const HELD: u8 = 4;\npub const BOUND: u8 = 5;\npub fn quiet() {}\npub enum Late { Timeout }";
    let user = "fn f(tag: u8) -> u8 { match tag { LIMIT => 1, FIRST | LAST => 2, quiet => 3 } }\nfn g(tag: Option<u8>) -> bool { matches!(tag, Some(HELD)) }\nfn h(tag: u8) -> u8 { match tag { BOUND @ 1 => 1, _ => 2 } }\nfn i(late: Late) { let Timeout = late; }";
    let sources = [source(lib, consts), source("crates/one/src/user.rs", user)];
    assert_eq!(dead(&sources), [unused(lib, 5, "BOUND"), unused(lib, 6, "quiet")]);
}

#[test]
fn a_name_that_only_contains_another_is_not_a_use() {
    let sources = [source("crates/one/src/lib.rs", "pub fn run() {}\nfn caller() { runner(); run_all(); }")];
    assert_eq!(dead(&sources), [unused("crates/one/src/lib.rs", 1, "run")]);
}

#[test]
fn a_reexport_is_no_use_but_a_method_call_a_trait_impl_method_and_a_name_captured_by_a_format_string_are() {
    let lib = "crates/one/src/lib.rs";
    let said = format!("pub fn said() -> String {{ format!(\"{{{0}:>4}} {{{{literal}}}} {{0}}\", 1) }}", "SHOWN");
    let text = [
        "pub use crate::inner::exported;",
        "pub fn exported() {}",
        "pub const SHOWN: &str = \"x\";",
        "pub fn read() {}",
        &said,
        "impl Display for Kept {",
        "    fn fmt(&self) {}",
        "}",
    ]
    .join("\n");
    let sources =
        [source(lib, &text), source("crates/one/src/user.rs", "fn caller(file: File) { file.read(); said(); }")];
    assert_eq!(dead(&sources), [unused(lib, 2, "exported")]);
}

#[test]
fn names_holding_legacy_or_oldest_are_refused_in_product_code() {
    let lib = "crates/one/src/lib.rs";
    let text = [
        "fn legacy_read() {}",
        "struct OldestThing;",
        "fn work() { let oldest = 1; let legacy_row = oldest; }",
        "fn older() {}",
    ]
    .join("\n");
    let sources = [
        source(lib, &text),
        source("crates/one/tests/suite/main.rs", "fn legacy_test() {}\n"),
        source("crates/testkit/src/lib.rs", "fn legacy_helper() {}\n"),
        source("xtask/src/lib.rs", "fn legacy_gate() {}\n"),
    ];
    assert_eq!(
        dead(&sources),
        [
            refused(lib, 1, "legacy_read"),
            refused(lib, 2, "OldestThing"),
            refused(lib, 3, "legacy_row"),
            refused(lib, 3, "oldest"),
        ]
    );
}

#[test]
fn a_name_that_only_holds_old_is_not_refused() {
    let sources = [source("crates/one/src/lib.rs", "fn older() { let golden = 1; let _ = golden; }")];
    assert_eq!(dead(&sources), Vec::<String>::new());
}

#[test]
fn a_name_that_only_its_own_code_mentions_is_dead() {
    let lib = "crates/one/src/lib.rs";
    let text = [
        "pub struct Spare;",
        "impl Spare { fn inner(&self) {} }",
        "impl fmt::Display for Spare {}",
        "pub fn again(left: u8) { again(left); }",
        "pub union Mixed { one: u8 }",
        "pub trait Walk { type Out; fn step(&self); fn pause(&self); }",
        "pub enum Kind { Whole, Halved }",
        "impl Walk for Held { fn step(&self) {} fn pause(&self) {} }",
        "fn f(held: &Held) { held.step(); g(Kind::Whole); }",
        "pub struct Given;",
        "impl Wide<Given> {}",
        "impl Walk for [Given] {}",
        "trait Quiet { fn hushed(&self); }",
        "enum Inner { Left }",
        "fn g(kind: Kind) { strange!(let); }",
    ]
    .join("\n");
    let expected = [unused(lib, 1, "Spare"), unused(lib, 4, "again"), unused(lib, 5, "Mixed")];
    let more = [unused(lib, 6, "pause"), unused(lib, 7, "Halved")];
    assert_eq!(dead(&[source(lib, &text)]), [expected.as_slice(), more.as_slice()].concat());
}

#[test]
fn a_method_that_only_calls_itself_is_dead() {
    let lib = "crates/one/src/lib.rs";
    let text = "pub struct Walker;\nimpl Walker {\n    pub fn walk(&self, deep: bool) { if deep { self.walk(false) } }\n    pub fn step(&self) {}\n}\nfn f(walker: &Walker) { walker.step(); other.walk(true); }";
    let alone = text.replace(" other.walk(true);", "");
    assert_eq!(dead(&[source(lib, text)]), Vec::<String>::new());
    assert_eq!(dead(&[source(lib, &alone)]), [unused(lib, 3, "walk")]);
}

#[test]
fn a_method_that_names_itself_through_its_own_type_is_dead_still() {
    let lib = "crates/one/src/lib.rs";
    let text = "pub struct Tree;\nimpl Tree {\n    pub fn depth(&self) -> u8 { Self::depth(self) }\n    pub fn width(&self) -> u8 { \
                Self::breadth(self) }\n    pub fn breadth(&self) -> u8 { 1 }\n}";
    let sources = [source(lib, text), source("crates/one/src/user.rs", "fn f(tree: &Tree) { tree.width(); }")];
    assert_eq!(dead(&sources), [unused(lib, 3, "depth")]);
}

#[test]
fn a_name_of_the_test_kit_that_the_product_alone_uses_is_alive() {
    let sources = [
        source("crates/testkit/src/lib.rs", "pub fn shared() {}"),
        source("crates/one/src/more.rs", "fn caller() { shared(); }"),
    ];
    assert_eq!(dead(&sources), Vec::<String>::new());
}

#[test]
fn a_method_call_is_a_method_using_itself_only_on_self_under_its_own_name() {
    let text = "pub struct A;\nimpl A {\n    pub fn go(&self) {}\n    pub fn other(&self) {}\n}\nstruct B;\nimpl B {\n    fn go(&self, held: &A) { held.go(); self.other(); }\n}\nfn f(a: A) {}";
    assert_eq!(dead(&[source("crates/one/src/lib.rs", text)]), Vec::<String>::new());
}
