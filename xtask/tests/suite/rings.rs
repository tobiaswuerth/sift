use xtask::rings;

use crate::{parsed_faults, source};

fn faults_of(files: &[(&str, &str)]) -> Vec<String> {
    let sources: Vec<_> = files.iter().map(|(path, text)| source(path, text)).collect();
    parsed_faults(&sources, rings::faults)
}

fn ring(root: &str, modules: &str) -> String {
    format!("{root}: the modules {modules} need each other in a ring: let them depend one way")
}

const ONE: &str = "crates/one/src/lib.rs";

#[test]
fn two_modules_that_need_each_other_are_a_ring() {
    let faults = faults_of(&[
        (ONE, "mod a; mod b;"),
        ("crates/one/src/a.rs", "use crate::b::Thing;"),
        ("crates/one/src/b.rs", "fn f() { crate::a::g(); }"),
    ]);
    assert_eq!(faults, [ring(ONE, "a, b")]);
}

#[test]
fn three_modules_in_a_ring_are_named_once_even_without_a_crate_root() {
    let faults = faults_of(&[
        ("crates/one/src/a.rs", "use crate::b;"),
        ("crates/one/src/b.rs", "use crate::c as renamed;"),
        ("crates/one/src/c.rs", "use crate::{d, a};"),
        ("crates/one/src/d.rs", "fn f() {}"),
    ]);
    assert_eq!(faults, [ring(ONE, "a, b, c")]);
}

#[test]
fn a_use_group_and_paths_to_other_crates_are_read() {
    let faults = faults_of(&[
        ("crates/one/src/a.rs", "use {crate::b, std::fmt};\nfn f() { std::mem::drop(1); }"),
        ("crates/one/src/b.rs", "fn f() { crate::a::g(); let value = Thing; }"),
    ]);
    assert_eq!(faults, [ring(ONE, "a, b")]);
}

#[test]
fn a_chain_a_self_reference_and_unknown_or_foreign_modules_are_no_ring() {
    let faults = faults_of(&[
        ("crates/one/src/a.rs", "use crate::b;\nuse crate::a::inner;\nuse crate::missing;\nuse crate::*;"),
        ("crates/one/src/b.rs", "use crate::c::Thing;\nuse super::a;\nuse self::c;\nuse other::a;"),
        ("crates/one/src/c.rs", "fn f() {}"),
        (ONE, "use crate::a;\nfn f() { a::g(); x(); }"),
        ("crates/one/src/main.rs", "use crate::c;"),
        ("crates/one/tests/t.rs", "use crate::a;"),
        ("build.rs", "use crate::a;"),
    ]);
    assert_eq!(faults, Vec::<String>::new());
}

#[test]
fn a_module_outside_a_ring_that_uses_it_is_not_in_the_ring() {
    let faults = faults_of(&[
        ("crates/one/src/a.rs", "use crate::b;"),
        ("crates/one/src/b.rs", "use crate::a;"),
        ("crates/one/src/c.rs", "use crate::a;"),
        ("crates/one/src/a/deep.rs", "fn f() {}"),
    ]);
    assert_eq!(faults, [ring(ONE, "a, b")]);
}

#[test]
fn the_same_names_in_two_packages_and_two_rings_in_one_are_kept_apart() {
    let faults = faults_of(&[
        ("crates/one/src/a.rs", "use crate::b;"),
        ("crates/two/src/b.rs", "use crate::a;"),
        ("crates/three/src/a.rs", "use crate::b;"),
        ("crates/three/src/b.rs", "use crate::a;"),
        ("crates/three/src/c.rs", "use crate::d;"),
        ("crates/three/src/d/mod.rs", "use crate::c;"),
    ]);
    let three = "crates/three/src/lib.rs";
    assert_eq!(faults, [ring(three, "a, b"), ring(three, "c, d")]);
}

#[test]
fn a_module_that_takes_what_the_crate_root_defines_while_the_root_uses_it_is_a_ring() {
    let by_use = faults_of(&[
        (ONE, "mod a;\nuse a::helper;\npub struct Thing;\nimpl Thing { fn inner() {} }"),
        ("crates/one/src/a.rs", "use crate::Thing;"),
    ]);
    assert_eq!(by_use, [ring(ONE, "a, lib")]);
    let by_path = faults_of(&[
        (ONE, "mod a;\nconst LIMIT: u8 = 1;\nfn run() { a::go(); }"),
        ("crates/one/src/a.rs", "fn go() { let most = crate::LIMIT; }"),
    ]);
    assert_eq!(by_path, [ring(ONE, "a, lib")]);
    let items =
        "pub enum E {}\npub union U { a: u8 }\npub trait T {}\npub type A = u8;\npub static S: u8 = 1;\npub fn f() {}";
    for name in ["E", "U", "T", "A", "S", "f"] {
        let module = format!("use crate::{name};");
        let found = faults_of(&[(ONE, &format!("mod a;\nuse a::x;\n{items}")), ("crates/one/src/a.rs", &module)]);
        assert_eq!(found, [ring(ONE, "a, lib")]);
    }
}

#[test]
fn a_name_the_root_exports_from_a_module_counts_as_that_module() {
    let exported = faults_of(&[
        (ONE, "mod a;\nmod b;\npub use b::Thing;\npub use crate::b::{Other as Renamed, deep::Deeper};"),
        ("crates/one/src/a.rs", "use crate::{Thing, Renamed, Deeper};"),
        ("crates/one/src/b.rs", "use crate::a::x;"),
    ]);
    assert_eq!(exported, [ring(ONE, "a, b")]);
    let globbed = faults_of(&[
        (ONE, "mod a;\nmod b;\npub use b::*;\nuse std::fmt;\nuse Alone as Other;\nuse Single;"),
        ("crates/one/src/a.rs", "use crate::Thing;\nuse crate::fmt;"),
        ("crates/one/src/b.rs", "use crate::a::x;"),
    ]);
    assert_eq!(globbed, Vec::<String>::new());
}

#[test]
fn the_modules_of_a_program_form_their_own_graph() {
    let program = "crates/cli/src/main.rs";
    let library = "crates/cli/src/lib.rs";
    let both = faults_of(&[
        (program, "mod settle;\nmod start;"),
        (library, "mod shared;\nmod other;"),
        ("crates/cli/src/settle.rs", "use crate::start::begin;"),
        ("crates/cli/src/start.rs", "use crate::settle::Plan;"),
        ("crates/cli/src/shared.rs", "use crate::other::x;"),
        ("crates/cli/src/other.rs", "use crate::shared::y;"),
    ]);
    assert_eq!(both, [ring(library, "other, shared"), ring(program, "settle, start")]);
    let alone = faults_of(&[
        (program, "mod settle;"),
        ("crates/cli/src/settle.rs", "use crate::start::begin;"),
        ("crates/cli/src/start.rs", "use crate::settle::Plan;"),
    ]);
    assert_eq!(alone, [ring(program, "settle, start")]);
}
