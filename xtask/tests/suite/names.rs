use xtask::names;

use crate::source;

#[test]
fn a_public_name_nothing_uses_is_dead() {
    let sources = [
        source(
            "crates/one/src/lib.rs",
            "pub fn used() {}\npub const fn unused() {}\npub struct Kept;\n    pub fn method_unused(&self) {}\npub(crate) fn inner() {}\nfn private() {}\npub mod name;",
        ),
        source("crates/one/src/user.rs", "fn caller() { used(); let _ = Kept; }"),
        source("crates/one/tests/all.rs", "fn test() { unused(); helper(); }"),
        source(
            "crates/testkit/src/lib.rs",
            "pub fn helper() {}\npub fn idle() {}\npub enum Shape {}\npub trait Idle {}\npub type Alias = u8;\npub static ONE: u8 = 1;\npub const TWO: u8 = 2;\npub fn é() {}",
        ),
    ];
    let expected = [
        "crates/one/src/lib.rs:2: unused is public and unused: remove it or use it",
        "crates/one/src/lib.rs:4: method_unused is public and unused: remove it or use it",
        "crates/testkit/src/lib.rs:2: idle is public and unused: remove it or use it",
        "crates/testkit/src/lib.rs:3: Shape is public and unused: remove it or use it",
        "crates/testkit/src/lib.rs:4: Idle is public and unused: remove it or use it",
        "crates/testkit/src/lib.rs:5: Alias is public and unused: remove it or use it",
        "crates/testkit/src/lib.rs:6: ONE is public and unused: remove it or use it",
        "crates/testkit/src/lib.rs:7: TWO is public and unused: remove it or use it",
        "crates/testkit/src/lib.rs:8: é is public and unused: remove it or use it",
    ];
    assert_eq!(names::faults(&sources), expected);
}

#[test]
fn a_name_used_by_the_test_kit_only_is_dead_for_the_product_but_alive_for_the_kit() {
    let sources = [
        source("crates/one/src/lib.rs", "pub fn shared() {}\npub fn twice() {}"),
        source("crates/testkit/src/lib.rs", "pub fn kit() { shared(); }"),
        source("crates/one/src/more.rs", "fn caller() { twice(); }"),
    ];
    assert_eq!(
        names::faults(&sources),
        [
            "crates/one/src/lib.rs:1: shared is public and unused: remove it or use it",
            "crates/testkit/src/lib.rs:1: kit is public and unused: remove it or use it",
        ]
    );
    assert_eq!(names::faults(&[]), Vec::<String>::new());
}

#[test]
fn a_name_that_only_contains_another_is_not_a_use() {
    let sources = [source("crates/one/src/lib.rs", "pub fn run() {}\nfn caller() { runner(); run_all(); }")];
    assert_eq!(names::faults(&sources), ["crates/one/src/lib.rs:1: run is public and unused: remove it or use it"]);
}
