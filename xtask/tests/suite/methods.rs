use xtask::methods;

use crate::{parsed_faults, source};

fn methods_of(count: usize) -> String {
    "    pub fn one(&self) {}\n".repeat(count)
}

fn counted(sources: &[xtask::sources::Source]) -> Vec<String> {
    parsed_faults(sources, methods::faults)
}

#[test]
fn ten_methods_are_fine_and_eleven_are_named() {
    assert_eq!(methods::MOST_METHODS, 10);
    let fits = format!("impl Held {{\n{}}}\n", methods_of(10));
    let over = format!("impl Held {{\n{}}}\n", methods_of(11));
    assert_eq!(counted(&[source("crates/one/src/a.rs", &fits)]), Vec::<String>::new());
    assert_eq!(
        counted(&[source("crates/one/src/a.rs", &over)]),
        ["crates/one: Held has 11 methods, the most is 10: split it"]
    );
}

#[test]
fn every_kind_of_method_counts_and_functions_inside_them_or_trait_impls_do_not() {
    let code = format!(
        "impl Crowded {{\n{}    const fn two() {{}}\n    pub(crate) async fn three() {{}}\n    pub(super) fn four() {{\n        fn nested() {{}}\n        let not_a_function = 1;\n    }}\n}}\nimpl fmt::Display for Crowded {{\n{}}}\n",
        methods_of(7),
        methods_of(3)
    );
    assert_eq!(counted(&[source("crates/one/src/a.rs", &code)]), Vec::<String>::new());
    let more = code.replacen("impl Crowded {\n", "impl Crowded {\n    pub fn extra() {}\n", 1);
    assert_eq!(
        counted(&[source("crates/one/src/a.rs", &more)]),
        ["crates/one: Crowded has 11 methods, the most is 10: split it"]
    );
}

#[test]
fn blocks_of_one_owner_add_up_across_files_and_inline_modules_and_packages_stay_apart() {
    let six = format!("impl Split {{\n{}}}\n", methods_of(6));
    let five = format!("mod inner {{\n    impl Split {{\n{}    }}\n}}\n", methods_of(5));
    let sources = [
        source("crates/one/src/a.rs", &six),
        source("crates/one/src/b.rs", &five),
        source("crates/one/tests/c.rs", &five),
        source("crates/two/src/a.rs", &six),
    ];
    assert_eq!(counted(&sources), ["crates/one: Split has 11 methods, the most is 10: split it"]);
}

#[test]
fn generics_where_clauses_and_traits_name_their_owner_and_unparsed_files_count_nothing() {
    let code = format!(
        "impl<T: Fn() -> u8> Wide<T>\nwhere\n    T: Send,\n{{\n{}}}\nimpl fmt::Display for Wide {{\n{}}}\npub(crate) trait Walk {{\n{}    fn bare(&self);\n}}\nimpl Empty {{}}\n",
        methods_of(6),
        methods_of(9),
        "    fn one(&self) {}\n".repeat(10)
    );
    assert_eq!(
        counted(&[source("crates/one/src/a.rs", &code)]),
        ["crates/one: Walk has 11 methods, the most is 10: split it"]
    );
    let wide = format!(
        "impl<T> Wide<T> {{\n{}}}\nimpl<'a, T: Iterator<Item = u8>> crate::Wide<T> {{\n{}}}\n",
        methods_of(5),
        methods_of(6)
    );
    assert_eq!(
        counted(&[source("crates/one/src/a.rs", &wide)]),
        ["crates/one: Wide has 11 methods, the most is 10: split it"]
    );
    let broken = format!("impl Broken {{\n{}\n", methods_of(11));
    assert_eq!(counted(&[source("crates/one/src/a.rs", &broken)]), Vec::<String>::new());
}

#[test]
fn methods_written_for_a_trait_of_the_workspace_count_and_those_for_a_foreign_trait_do_not() {
    let code = format!(
        "impl Walker {{\n{}}}\nimpl Steps for Walker {{\n{}}}\nimpl Iterator for Walker {{\n{}}}\n",
        methods_of(6),
        methods_of(5),
        methods_of(9)
    );
    let sources =
        [source("crates/one/src/a.rs", &code), source("crates/two/src/b.rs", "mod inner {\n    pub trait Steps {}\n}")];
    assert_eq!(counted(&sources), ["crates/one: Walker has 11 methods, the most is 10: split it"]);
}

#[test]
fn a_type_or_a_trait_under_another_name_is_counted_as_itself() {
    let held = format!("impl Held {{\n{}}}\n", methods_of(6));
    let more = format!(
        "use crate::a::Held;\nuse crate::walk::Walk as Step;\ntype Other = Held;\nimpl Step for Other {{\n{}}}\n",
        methods_of(5)
    );
    let sources = [
        source("crates/one/src/a.rs", &held),
        source("crates/one/src/b.rs", &more),
        source("crates/one/src/walk.rs", "pub trait Walk {}"),
    ];
    assert_eq!(counted(&sources), ["crates/one: Held has 11 methods, the most is 10: split it"]);
}

#[test]
fn types_of_different_tests_and_types_without_a_name_of_their_own_do_not_add_up() {
    let fake = format!("impl Fake {{\n{}}}\n", methods_of(6));
    let written = |kind: &str| format!("impl Walk for {kind} {{\n{}}}\n", methods_of(6));
    let spread = [written("&One"), written("[Two]"), written("T"), "pub trait Walk {}".to_owned()].concat();
    let sources = [
        source("crates/one/tests/suite/a.rs", &fake),
        source("crates/one/tests/suite/b.rs", &fake),
        source("crates/one/src/a.rs", &spread.replacen("impl Walk for T", "impl<T> Walk for T", 1)),
        source("crates/one/src/b.rs", &written("T").replacen("impl", "impl<T>", 1)),
    ];
    assert_eq!(counted(&sources), Vec::<String>::new());
    let crowded = format!("impl Fake {{\n{}}}\n", methods_of(11));
    assert_eq!(
        counted(&[source("crates/one/tests/suite/a.rs", &crowded)]),
        ["crates/one/tests/suite/a.rs: Fake has 11 methods, the most is 10: split it"]
    );
}

#[test]
fn the_methods_written_on_a_trait_object_are_counted_for_it() {
    let over = format!("impl dyn Files {{\n{}}}\nimpl dyn Files + Send {{\n{}}}\n", methods_of(6), methods_of(5));
    assert_eq!(
        counted(&[source("crates/one/src/a.rs", &over)]),
        ["crates/one: dyn Files has 11 methods, the most is 10: split it"]
    );
    let fits = format!("impl dyn Files {{\n{}}}\nimpl dyn 'static + Shown {{\n{}}}\n", methods_of(6), methods_of(5));
    assert_eq!(counted(&[source("crates/one/src/a.rs", &fits)]), Vec::<String>::new());
}
