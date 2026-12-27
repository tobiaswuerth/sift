use xtask::levels::{self, LATER, THIN, UNDECLARED};

use crate::{parsed_faults, source};

fn faults_of(files: &[(&str, &str)]) -> Vec<String> {
    let sources: Vec<_> = files.iter().map(|(path, text)| source(path, text)).collect();
    parsed_faults(&sources, levels::faults)
}

fn later(root: &str, user: &str, wanted: &str) -> String {
    format!("{root}: {user} uses {wanted}, which is declared after it: {LATER}")
}

const ONE: &str = "crates/one/src/lib.rs";

#[test]
fn a_module_may_use_only_modules_declared_before_it() {
    let ordered = [
        (ONE, "mod b;\nmod a;"),
        ("crates/one/src/a.rs", "use crate::b::Thing;\nfn f() { crate::b::g(); }"),
        ("crates/one/src/b.rs", "use std::fmt;\nfn g() {}"),
    ];
    assert_eq!(faults_of(&ordered), Vec::<String>::new());
    let reversed = [(ONE, "mod a;\nmod b;"), ordered[1], ordered[2]];
    assert_eq!(faults_of(&reversed), [later(ONE, "a", "b")]);
}

#[test]
fn every_way_of_naming_a_sibling_is_read_and_each_pair_is_named_once() {
    let files = [
        (
            ONE,
            "pub mod a;\npub(crate) mod b;\nmod c;\nmod d;\npub use d::Exported;\npub use crate::c::{Inner as Renamed, self};",
        ),
        (
            "crates/one/src/a.rs",
            "use crate::{b, c::Thing};\nuse super::d;\nfn f() -> crate::b::Kind { crate::Exported::new(); crate::Renamed::go() }",
        ),
        ("crates/one/src/b.rs", "use self::inner::x;\nuse super::super::outside;\nuse crate::*;\nuse crate::Unknown;"),
        ("crates/one/src/c.rs", "fn f() {}"),
        ("crates/one/src/d.rs", "fn f() {}"),
    ];
    let expected = [later(ONE, "a", "b"), later(ONE, "a", "c"), later(ONE, "a", "d")];
    assert_eq!(faults_of(&files), expected);
}

#[test]
fn module_folders_order_their_own_children_and_a_child_may_use_its_parent() {
    let files = [
        (ONE, "mod json;"),
        (
            "crates/one/src/json/mod.rs",
            "mod calls;\nmod parsed;\npub(crate) fn keyed() {}\nfn f() { calls::decoded(); }",
        ),
        ("crates/one/src/json/calls.rs", "use super::keyed;\nuse super::parsed::Shape;"),
        ("crates/one/src/json/parsed.rs", "use crate::json::calls::decoded;\nuse super::super::json::keyed;"),
    ];
    assert_eq!(faults_of(&files), [later("crates/one/src/json/mod.rs", "calls", "parsed")]);
}

#[test]
fn a_crate_root_holds_only_modules_and_imports_and_a_program_also_its_main_and_allocator() {
    let library = "mod a;\nuse a::Thing;\npub fn helper() {}\npub struct Kept;\nimpl Kept {}\npub enum Kind {}\npub union U { x: u8 }\npub trait T {}\npub type A = u8;\nconst LIMIT: u8 = 1;\nstatic SHARED: u8 = 1;\nmacro_rules! said { () => {} }\nfn main() {}";
    let program = "mod settle;\n#[global_allocator]\nstatic ALLOCATOR: Alloc = Alloc;\nfn main() { settle::run(); }\nfn run() {}\nstruct Arguments;\nstatic SHARED: u8 = 1;";
    let faults = faults_of(&[
        (ONE, library),
        ("crates/one/src/a.rs", "pub struct Thing;"),
        ("crates/two/src/main.rs", program),
        ("crates/two/src/settle.rs", "pub fn run() {}"),
    ]);
    let held = |root: &str, line: usize, name: &str| format!("{root}:{line}: {name}: {THIN}");
    let two = "crates/two/src/main.rs";
    let expected = [
        held(ONE, 3, "helper"),
        held(ONE, 4, "Kept"),
        held(ONE, 5, "impl"),
        held(ONE, 6, "Kind"),
        held(ONE, 7, "U"),
        held(ONE, 8, "T"),
        held(ONE, 9, "A"),
        held(ONE, 10, "LIMIT"),
        held(ONE, 11, "SHARED"),
        held(ONE, 12, "macro"),
        held(ONE, 13, "main"),
        held(two, 5, "run"),
        held(two, 6, "Arguments"),
        held(two, 7, "SHARED"),
    ];
    assert_eq!(faults, expected);
}

#[test]
fn a_module_file_that_no_mod_line_declares_is_named() {
    let files = [
        (ONE, "mod a;"),
        ("crates/one/src/a.rs", "fn f() {}"),
        ("crates/one/src/a/deep.rs", "fn f() {}"),
        ("crates/one/src/orphan.rs", "fn f() {}"),
        ("crates/rootless/src/b.rs", "fn f() {}"),
        ("crates/one/tests/suite/main.rs", "mod helpers;"),
        ("build.rs", "fn main() {}"),
    ];
    let undeclared = |path: &str| format!("{path}: {UNDECLARED}");
    let expected = [
        undeclared("crates/one/src/a/deep.rs"),
        undeclared("crates/one/src/orphan.rs"),
        undeclared("crates/rootless/src/b.rs"),
    ];
    assert_eq!(faults_of(&files), expected);
}

#[test]
fn the_modules_of_a_program_are_ordered_by_its_own_root() {
    let program = "crates/cli/src/main.rs";
    let library = "crates/cli/src/lib.rs";
    let faults = faults_of(&[
        (program, "mod settle;\nmod start;"),
        (library, "mod shared;\nmod other;"),
        ("crates/cli/src/settle.rs", "use crate::start::begin;"),
        ("crates/cli/src/start.rs", "fn begin() {}"),
        ("crates/cli/src/shared.rs", "use crate::other::x;"),
        ("crates/cli/src/other.rs", "fn x() {}"),
    ]);
    assert_eq!(faults, [later(library, "shared", "other"), later(program, "settle", "start")]);
    let alone = faults_of(&[
        (program, "mod start;\nmod settle;"),
        ("crates/cli/src/settle.rs", "use crate::start::begin;"),
        ("crates/cli/src/start.rs", "fn begin() {}"),
    ]);
    assert_eq!(alone, Vec::<String>::new());
}

#[test]
fn items_imports_and_modules_nested_below_the_top_of_a_root_are_not_its_own() {
    let program = "crates/two/src/main.rs";
    let faults = faults_of(&[
        (
            program,
            "mod settle;\nfn main() {\n    mod nested {}\n    use crate::settle::run;\n    struct Local;\n    run();\n}",
        ),
        ("crates/two/src/settle.rs", "pub fn run() {}"),
    ]);
    assert_eq!(faults, Vec::<String>::new());
}

#[test]
fn a_macro_argument_counts_as_a_use_and_an_inline_module_is_held_by_its_root() {
    let files = [
        (ONE, "mod a;\nmod later;\nmod inner { pub fn everything() {} }"),
        ("crates/one/src/a.rs", "fn f() -> String { format!(\"{}\", crate::later::last()) }"),
        ("crates/one/src/later.rs", "pub fn last() -> u8 { 1 }"),
    ];
    assert_eq!(faults_of(&files), [format!("{ONE}:3: inner: {THIN}"), later(ONE, "a", "later")]);
}

#[test]
fn a_sibling_reached_through_a_re_export_of_an_item_or_a_module_is_read() {
    let files = |root: &'static str, user: &'static str| {
        [
            (ONE, root),
            ("crates/one/src/a.rs", user),
            ("crates/one/src/b.rs", "pub fn g() {}"),
            ("crates/one/src/c.rs", ""),
        ]
    };
    let item = files("mod a;\nmod b;\nmod c;\npub use self::b::g;", "fn f() { crate::g(); }");
    assert_eq!(faults_of(&item), [later(ONE, "a", "b")]);
    let module = files("mod a;\nmod b;\nmod c;\npub use b as second;", "use super::second::g;");
    assert_eq!(faults_of(&module), [later(ONE, "a", "b")]);
}

#[test]
fn a_test_file_that_no_mod_line_declares_is_named() {
    let files = [
        (ONE, "mod a;"),
        ("crates/one/src/a.rs", ""),
        ("crates/one/tests/suite/main.rs", "mod held;\n#[cfg(windows)]\nmod shares;\nfn helper() {}"),
        ("crates/one/tests/suite/held.rs", "mod deep;\nuse crate::shares;"),
        ("crates/one/tests/suite/held/deep.rs", ""),
        ("crates/one/tests/suite/held/lost.rs", ""),
        ("crates/one/tests/suite/hostile.rs", "#[test]\nfn t() { assert!(true); }"),
        ("crates/one/tests/suite/shares.rs", ""),
        ("crates/one/tests/suite/apart/one.rs", ""),
        ("crates/two/tests/suite/held.rs", ""),
    ];
    let expected = [
        "crates/one/tests/suite/apart/one.rs",
        "crates/one/tests/suite/held/lost.rs",
        "crates/one/tests/suite/hostile.rs",
        "crates/two/tests/suite/held.rs",
    ];
    assert_eq!(faults_of(&files), expected.map(|path| format!("{path}: {UNDECLARED}")));
}

#[test]
fn a_module_declared_later_is_seen_through_every_way_up() {
    let used = |text: &str| {
        let files = [(ONE, "mod a;\nmod b;"), ("crates/one/src/a.rs", text), ("crates/one/src/b.rs", "fn g() {}")];
        faults_of(&files)
    };
    let forward = [
        "use self::super::b::g;",
        "use crate as root;\nfn f() { root::b::g(); }",
        "use super as up;\nuse up::b::g;",
        "fn f() { use crate as root; root::b::g(); }",
        "mod inner { use super::super::b::g; }",
        "mod inner { mod deep { fn f() { super::super::super::b::g(); } } }",
        "mod inner { use crate::b::g; }",
    ];
    assert_eq!(forward.map(used), std::array::from_fn::<_, 7, _>(|_| vec![later(ONE, "a", "b")]));
    let kept = [
        "mod inner { use super::b::g; }\nmod b { fn g() {} }",
        "mod inner { use self::b::g; mod b { fn g() {} } }",
        "mod inner { mod deep { use super::b::g; } mod b {} }",
        "use crate as b;\nfn f() { b::a::g(); }",
    ];
    assert_eq!(kept.map(used), [const { Vec::<String>::new() }; 4]);
}

#[test]
fn a_module_written_inside_its_root_declares_no_file() {
    let files = [
        (ONE, "mod a;\nmod waits { pub fn everything() {} }"),
        ("crates/one/src/a.rs", "fn f() {}"),
        ("crates/one/src/waits.rs", "fn g() {}"),
    ];
    let undeclared = "crates/one/src/waits.rs: no `mod` line declares this module: declare it or remove the file";
    assert_eq!(faults_of(&files), [format!("{ONE}:2: waits: {THIN}"), undeclared.to_owned()]);
}

#[test]
fn a_path_that_goes_up_twice_is_read_from_two_modules_above() {
    let files = [
        (ONE, "mod json;\nmod c;"),
        ("crates/one/src/json/mod.rs", "mod calls;"),
        ("crates/one/src/json/calls.rs", "use super::super::c::g;"),
        ("crates/one/src/c.rs", "pub fn g() {}"),
    ];
    assert_eq!(faults_of(&files), [later(ONE, "json", "c")]);
}
