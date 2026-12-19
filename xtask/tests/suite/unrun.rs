use std::path::Path;

use xtask::processes::Run;
use xtask::unrun::{explain, unrun};

const NEVER: &str = "no test runs this function or closure: test it, or remove it if nothing can reach it";

fn function(file: &str, place: [u64; 2], count: u64) -> String {
    let [line, column] = place;
    let end = column.saturating_add(9);
    format!(
        r#"{{"name": "f", "count": {count}, "regions": [[{line}, {column}, {line}, {end}, 0, 0, 0, 0]], "filenames": ["{file}"]}}"#
    )
}

fn report(functions: &[String]) -> String {
    format!(
        r#"{{"data": [{{"files": [], "functions": [{}]}}], "type": "llvm.coverage.json.export"}}"#,
        functions.join(", ")
    )
}

#[test]
fn a_function_or_closure_no_test_runs_is_named_by_file_line_and_column() {
    let found = unrun(
        &report(&[
            function("/work/crates/one/src/a.rs", [12, 5], 0),
            function("/work/crates/one/src/a.rs", [12, 40], 0),
            function("/work/crates/one/src/a.rs", [3, 1], 7),
            function("/work/xtask/src/b.rs", [9, 20], 0),
        ]),
        Path::new("/work"),
    );
    let expected = [
        format!("crates/one/src/a.rs:12:5: {NEVER}"),
        format!("crates/one/src/a.rs:12:40: {NEVER}"),
        format!("xtask/src/b.rs:9:20: {NEVER}"),
    ];
    assert_eq!(found, expected);
}

#[test]
fn a_function_that_ran_in_one_program_is_not_named_for_another_where_it_did_not() {
    let twice = [function("/work/crates/one/src/a.rs", [12, 5], 0), function("/work/crates/one/src/a.rs", [12, 5], 3)];
    assert_eq!(unrun(&report(&twice), Path::new("/work")), Vec::<String>::new());
    let reversed =
        [function("/work/crates/one/src/a.rs", [12, 5], 3), function("/work/crates/one/src/a.rs", [12, 5], 0)];
    assert_eq!(unrun(&report(&reversed), Path::new("/work")), Vec::<String>::new());
}

#[test]
fn tests_and_code_outside_the_repository_are_not_named() {
    let outside = [
        function("/work/crates/one/tests/suite/a.rs", [4, 1], 0),
        function("/elsewhere/registry/dep/src/lib.rs", [4, 1], 0),
    ];
    assert_eq!(unrun(&report(&outside), Path::new("/work")), Vec::<String>::new());
}

#[test]
fn a_report_that_is_no_report_says_so_and_one_without_functions_names_nothing() {
    let unread = unrun("cargo 1.0.0", Path::new("/work"));
    assert_eq!(unread, ["the coverage report could not be read: expected value at line 1 column 1"]);
    assert_eq!(unrun("{}", Path::new("/work")), Vec::<String>::new());
    assert_eq!(unrun(r#"{"data": [{"files": []}]}"#, Path::new("/work")), Vec::<String>::new());
    let shapeless =
        r#"{"data": [{"functions": [{"count": 0}, {"count": 0, "filenames": ["/work/crates/one/src/a.rs"]}]}]}"#;
    assert_eq!(unrun(shapeless, Path::new("/work")), Vec::<String>::new());
}

#[test]
fn explaining_runs_the_report_and_says_what_it_finds_or_that_it_did_not_start() {
    let mut said = Vec::new();
    let version = Run { program: "cargo", arguments: &["--version"], environment: &[], packages: &[] };
    explain(&version, Path::new("."), &mut |line| said.push(line.to_owned()));
    assert_eq!(said, ["the coverage report could not be read: expected value at line 1 column 1"]);
    said.clear();
    let absent = Run { program: "no-such-program-of-the-gate", arguments: &[], environment: &[], packages: &[] };
    explain(&absent, Path::new("."), &mut |line| said.push(line.to_owned()));
    assert_eq!(said.len(), 1);
    assert_eq!(said.first().map(|line| line.starts_with("no-such-program-of-the-gate did not start: ")), Some(true));
}
