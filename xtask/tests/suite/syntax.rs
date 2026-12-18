use xtask::syntax::{self, Function};

use crate::source;

const CODE: &str = "\
fn free() {
    fn nested() {}
}
struct Held;
impl Held {
    fn own(&self) {}
}
impl Display for Held {
    fn show(&self) {}
}
impl Tool for [u8] {
    fn raw(&self) {}
}
trait Walk {
    fn step(&self);
    fn run(&self) {
    }
}
#[test]
fn checks() {}
";

fn described(function: &Function<'_>) -> String {
    format!("{} {} {} {}", function.titled(), function.given, function.test(), function.line())
}

#[test]
fn every_function_is_listed_with_its_owner_and_whether_it_belongs_to_a_trait_impl() {
    let sources = [source("crates/one/src/a.rs", CODE)];
    let trees = syntax::parse(&sources);
    let first = trees.parsed.first().map_or_else(Vec::new, syntax::functions);
    let shown: Vec<String> = first.iter().map(described).collect();
    assert_eq!(
        shown,
        [
            "free false false 1",
            "nested false false 2",
            "Held::own false false 6",
            "Held::show true false 9",
            "impl::raw true false 12",
            "Walk::step false false 15",
            "Walk::run false false 16",
            "checks false true 20",
        ]
    );
}

#[test]
fn the_lines_of_a_function_run_from_its_signature_to_its_closing_brace() {
    let sources = [source("crates/one/src/a.rs", CODE)];
    let trees = syntax::parse(&sources);
    let first = trees.parsed.first().map_or_else(Vec::new, syntax::functions);
    let ranges: Vec<Option<std::ops::Range<usize>>> = first.iter().map(Function::lines).collect();
    assert_eq!(
        ranges,
        [Some(0..3), Some(1..2), Some(5..6), Some(8..9), Some(11..12), None, Some(15..17), Some(19..20)]
    );
    let names: Vec<String> = first.iter().map(Function::name).collect();
    assert_eq!(names, ["free", "nested", "own", "show", "raw", "step", "run", "checks"]);
    let owners: Vec<&str> = first.iter().map(|function| function.path).collect();
    assert_eq!(owners, ["crates/one/src/a.rs"; 8]);
}

#[test]
fn a_file_that_is_no_rust_is_named_with_its_line_and_the_rest_still_parses() {
    let sources = [
        source("crates/one/src/good.rs", "fn good() {}"),
        source("crates/one/src/bad.rs", "fn fine() {}\nfn (broken) {}"),
        source("crates/one/src/empty.rs", ""),
    ];
    let trees = syntax::parse(&sources);
    let parsed: Vec<&str> = trees.parsed.iter().map(|one| one.source.path.as_str()).collect();
    assert_eq!(parsed, ["crates/one/src/good.rs", "crates/one/src/empty.rs"]);
    assert_eq!(trees.faults, ["crates/one/src/bad.rs:2: this is no Rust: expected identifier"]);
}
