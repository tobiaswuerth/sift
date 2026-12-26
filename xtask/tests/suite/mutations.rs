use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::json;
use tempfile::tempdir;
use xtask::ledger::{self, Known};
use xtask::mutations::{self, Fate, Mutation, Selection};
use xtask::programs::Handed;
use xtask::syntax;
use xtask::tries::Tool;

use crate::{Tested, failure, put, source};

pub(crate) const CAUGHT: &str = "CaughtMutant";
pub(crate) const LAGGED: &str = "Lagged";
pub(crate) const UNSTARTED: &str = "Unstarted";
pub(crate) const MISSED: &str = "MissedMutant";
pub(crate) const TIMED_OUT: &str = "Timeout";
pub(crate) const UNVIABLE: &str = "Unviable";
pub(crate) const STAYING: &str =
    "what an earlier run left in the folder of the copies stays for now and costs room only";
pub(crate) const LEFT: &str = "the copies of this run stay until the next one clears them";

pub(crate) fn listed(root: &Path, files: &[String]) -> io::Result<String> {
    let mut found = String::new();
    for file in files {
        let text = fs::read_to_string(root.join(file))?;
        for (row, line) in (1..).zip(text.lines()) {
            let named = line.split_once("fn ").and_then(|(_, rest)| rest.split_once('('));
            let named = named.map(|(name, _)| format!("{file}:{row}:5: replace {name} with ()\n"));
            found.push_str(&named.unwrap_or_default());
        }
    }
    Ok(found)
}

pub(crate) struct Ended<'a> {
    pub(crate) line: &'a str,
    pub(crate) summary: &'a str,
}

pub(crate) fn logged(summary: &str) -> String {
    format!("log/{summary}.log")
}

pub(crate) const FAILED_RUN: &str =
    "     Summary [   0.031s] 3/845 tests run: 2 passed, 1 failed, 0 skipped\nerror: test run failed\n";
pub(crate) const LAGGED_RUN: &str =
    "     Summary [  10.031s] 3/845 tests run: 2 passed, 1 timed out, 0 skipped\nerror: test run failed\n";

pub(crate) const UNSTARTED_RUN: &str =
    "     Summary [   0.031s] 3/845 tests run: 2 passed, 1 exec failed, 0 skipped\nerror: test run failed\n";

pub(crate) fn report(root: &Path, ends: &[Ended<'_>]) -> io::Result<()> {
    let outcome = |end: &Ended<'_>| {
        let mutant = json!({ "Mutant": { "name": end.line } });
        let summary = if [LAGGED, UNSTARTED].contains(&end.summary) { CAUGHT } else { end.summary };
        json!({ "scenario": mutant, "summary": summary, "log_path": logged(end.summary) })
    };
    for (summary, log) in [(CAUGHT, FAILED_RUN), (LAGGED, LAGGED_RUN), (UNSTARTED, UNSTARTED_RUN)] {
        put(root, &format!("target/mutants.out/{}", logged(summary)), log)?;
    }
    let baseline = json!({ "scenario": "Baseline", "summary": "Success", "log_path": "log/baseline.log" });
    let outcomes: Vec<_> = std::iter::once(baseline).chain(ends.iter().map(outcome)).collect();
    put(root, "target/mutants.out/outcomes.json", &json!({ "outcomes": outcomes }).to_string())
}

pub(crate) fn ended(root: &Path, selection: &Selection, but: &[Ended<'_>]) -> io::Result<i32> {
    let all = listed(root, &selection.files)?;
    let spoken = |line: &str| but.iter().any(|end| end.line == line);
    let caught = all.lines().filter(|line| !spoken(line)).map(|line| Ended { line, summary: CAUGHT });
    let ends: Vec<Ended<'_>> =
        caught.chain(but.iter().map(|end| Ended { line: end.line, summary: end.summary })).collect();
    report(root, &ends)?;
    let codes = ends.iter().map(|end| match end.summary {
        TIMED_OUT => 3,
        MISSED => 2,
        _ => 0,
    });
    Ok(codes.max().unwrap_or(0))
}

pub(crate) fn caught(root: &Path, selection: &Selection) -> io::Result<i32> {
    ended(root, selection, &[])
}

pub(crate) fn tool<'a>(root: &'a Path, mutate: &'a dyn Fn(&Path, &Selection) -> io::Result<i32>) -> Tool<'a> {
    Tool { root, list: &listed, mutate, print: &|_| Ok(String::new()), excused: &[], clock: &crate::Still }
}

pub(crate) fn copies(root: &Path) -> PathBuf {
    let key: String = xtask::seal::hashed(root.as_os_str().as_encoded_bytes()).chars().take(8).collect();
    std::env::temp_dir().join(format!("sift-mutants-{key}"))
}

const PAIRED: &str = "#[cfg(unix)]\nfn told() -> bool {\n    true\n}\n#[cfg(not(unix))]\nfn told() -> bool {\n    true\n}\nmod inner {\n    fn told() {}\n}\n";

fn known() -> Vec<Known> {
    let sources = [source("crates/one/src/a.rs", PAIRED), source("crates/one/src/b.rs", "fn other() {}\n")];
    ledger::known(&syntax::parse(&sources).parsed)
}

const LISTING: &str = "crates/one/src/b.rs:1:12: replace other with (1)\ncrates/one/src/a.rs:7:5: replace told -> bool with false\ncrates/one/src/a.rs:3:5: replace told -> bool with false\ncrates/one/src/a.rs:7:5: delete ! in told\ncrates/one/src/a.rs:9:1: replace + with - in told\n";

#[test]
fn a_mutant_belongs_to_the_chosen_functions_on_whose_lines_it_lies_and_is_selected_by_its_place() -> Tested {
    let known = known();
    let second: Vec<&Known> = known.iter().filter(|one| one.key.ends_with("told#2") || one.name == "other").collect();
    let found = mutations::gathered(&second, LISTING)?;
    let lines: Vec<&str> = found.iter().map(Mutation::line).collect();
    assert_eq!(
        lines,
        [
            "crates/one/src/a.rs:7:5: replace told -> bool with false",
            "crates/one/src/a.rs:7:5: delete ! in told",
            "crates/one/src/b.rs:1:12: replace other with (1)",
        ]
    );
    let changes: Vec<&str> = found.iter().map(Mutation::change).collect();
    assert_eq!(changes, ["replace told -> bool with false", "delete ! in told", "replace other with (1)"]);
    let held: Vec<bool> = found.iter().flat_map(|one| second.iter().map(|function| one.within(function))).collect();
    assert_eq!(held, [true, false, true, false, false, true]);
    let selection = mutations::selection(&found);
    assert_eq!(selection.files, ["crates/one/src/a.rs", "crates/one/src/b.rs"]);
    assert_eq!(selection.pattern, r"^(?:crates/one/src/a\.rs:(?:7)|crates/one/src/b\.rs:(?:1)):");
    Ok(())
}

#[test]
fn a_listed_line_that_names_no_place_in_the_chosen_files_is_an_error() {
    let known = known();
    let chosen: Vec<&Known> = known.iter().collect();
    for line in [
        "crates\\one\\src\\a.rs:3:5: replace told",
        "crates/one/src/c.rs:3:5: replace told",
        "crates/one/src/a.rs:three:5: replace told",
        "crates/one/src/a.rs:3:five: replace told",
        "a.rs: replace told",
        "no place at all",
    ] {
        let said = failure(mutations::gathered(&chosen, line).map(|found| found.len()));
        assert_eq!(said, format!("`{line}` names no place in the chosen files"));
    }
}

#[test]
fn the_mutation_tool_copies_no_ignored_folder_and_mutates_only_the_chosen_files_and_places() {
    let selection = Selection {
        files: vec!["crates/one/src/lib.rs".to_owned(), "crates/one/src/more.rs".to_owned()],
        pattern: "one".to_owned(),
        alone: false,
    };
    let expected = [
        "mutants",
        "--no-shuffle",
        "--test-tool",
        "nextest",
        "--output",
        "target",
        "--cap-lints",
        "true",
        "--gitignore",
        "true",
        "--minimum-test-timeout",
        "60",
        "--file",
        "crates/one/src/lib.rs",
        "--file",
        "crates/one/src/more.rs",
        "--re",
        "one",
        "--jobs",
    ];
    assert_eq!(mutations::arguments(&selection), [&expected[..], &["4"]].concat());
    let alone = Selection { alone: true, ..selection };
    assert_eq!(mutations::arguments(&alone), [&expected[..], &["1"]].concat());
}

#[test]
fn the_tests_under_mutation_are_told_where_the_programs_lie_and_build_in_no_folder_of_the_gate() -> Tested {
    let selection = Selection { files: vec!["a.rs".to_owned()], pattern: "one".to_owned(), alone: false };
    let handed = [
        Handed { name: "SIFT_TEST_MODEL", path: PathBuf::from("built/sift-model") },
        Handed { name: "SIFT_TEST_CONVERT", path: PathBuf::from("built/sift-convert") },
    ];
    let command = mutations::mutating(Path::new("workspace"), &selection, &handed)?;
    let told = |name: &str| command.get_envs().find(|(variable, _)| *variable == name).map(|(_, value)| value);
    assert_eq!(told("SIFT_TEST_MODEL"), Some(Some("built/sift-model".as_ref())));
    assert_eq!(told("SIFT_TEST_CONVERT"), Some(Some("built/sift-convert".as_ref())));
    assert_eq!(told("CARGO_TARGET_DIR"), Some(None));
    let named = if cfg!(windows) { &["TMP", "TEMP"][..] } else { &["TMPDIR"] };
    let place = copies(Path::new("workspace"));
    assert!(named.iter().all(|name| told(name) == Some(Some(place.as_os_str()))), "{place:?}");
    assert_ne!(place, copies(Path::new("another")));
    let share = std::thread::available_parallelism()?.get().div_ceil(4).to_string();
    assert_eq!(told("NEXTEST_TEST_THREADS"), Some(Some(share.as_ref())));
    assert_eq!(told("NEXTEST_PROFILE"), Some(Some("mutants".as_ref())));
    assert_eq!(told("CARGO_TERM_COLOR"), Some(Some("never".as_ref())));
    let lone = Selection { files: Vec::new(), pattern: "one".to_owned(), alone: true };
    let lone = mutations::mutating(Path::new("workspace"), &lone, &handed)?;
    let set: Vec<_> = lone.get_envs().filter(|(name, _)| name.to_string_lossy().starts_with("NEXTEST_")).collect();
    assert!(set.contains(&("NEXTEST_PROFILE".as_ref(), Some("mutants".as_ref()))), "{set:?}");
    assert!(set.iter().all(|(name, _)| *name != "NEXTEST_TEST_THREADS"), "{set:?}");
    assert_eq!(command.get_program(), "cargo");
    assert_eq!(command.get_current_dir(), Some(Path::new("workspace")));
    let given: Vec<_> = command.get_args().map(std::ffi::OsStr::to_string_lossy).collect();
    assert_eq!(given, mutations::arguments(&selection));
    Ok(())
}

#[test]
fn a_mutant_that_was_not_built_is_refused_only_where_the_compiler_names_a_place_in_the_code() -> Tested {
    let cases = [
        ("   Compiling one\nerror[E0277]: no Default\n --> crates\\one\\src\\a.rs:3:5\n", Fate::Refused),
        ("warning: unused\n --> a.rs:1:1\nerror: linking with `link.exe` failed\n  = note: no space\n", Fate::Unbuilt),
        ("error: linking failed\nwarning: unused\n --> a.rs:1:1\n", Fate::Unbuilt),
        ("error: no Default\n  |\n  = note: more\n --> a.rs:1:1\n", Fate::Refused),
        ("", Fate::Unbuilt),
    ];
    for (log, fate) in cases {
        let folder = tempdir()?;
        report(folder.path(), &[Ended { line: "one", summary: UNVIABLE }])?;
        put(folder.path(), "target/mutants.out/log/Unviable.log", log)?;
        assert_eq!(mutations::fates(folder.path())?, BTreeMap::from([("one".to_owned(), fate)]), "{log}");
    }
    Ok(())
}

#[test]
fn only_a_test_that_failed_catches_a_mutant_and_one_out_of_time_leaked_or_not_started_does_not() -> Tested {
    let cases = [
        (FAILED_RUN, Fate::Caught),
        (LAGGED_RUN, Fate::Lagged),
        ("     Summary [  10.0s] 845 tests run: 842 passed (1 slow), 2 failed, 1 timed out, 0 skipped\n", Fate::Caught),
        ("     Summary [  10.0s] 9 tests run: 7 passed, 1 exec failed, 1 timed out, 0 skipped\n", Fate::Unstarted),
        ("     Summary [  10.0s] 41/845 tests run: 40 passed, 1 timed out, 12 skipped\n", Fate::Lagged),
        ("     Summary [  10.0s] 1 test run: 0 passed, 1 timed out, 0 skipped\n", Fate::Lagged),
        ("2 tests run: 1 failed\n     Summary [ 1s] 2 tests run: 1 passed, 1 timed out, 0 skipped\n", Fate::Lagged),
        ("2 tests run: 1 timed out\n     Summary [ 1s] 2 tests run: 1 passed, 1 failed, 0 skipped\n", Fate::Caught),
        ("     Summary [   2.1s] 3 tests run: 2 passed, 1 failed (1 due to being leaky), 0 skipped\n", Fate::Lagged),
        ("     Summary [   2.1s] 1 test run: 0 passed, 1 failed (1 due to being leaky), 0 skipped\n", Fate::Lagged),
        (
            "     Summary [  10.1s] 9 tests run: 5 passed (1 slow, 1 leaky), 2 failed (2 due to being leaky), 2 timed out, 0 skipped\n",
            Fate::Lagged,
        ),
        ("     Summary [   2.1s] 9 tests run: 7 passed, 2 failed (1 due to being leaky), 0 skipped\n", Fate::Caught),
        ("     Summary [   2.1s] 19 tests run: 8 passed, 11 failed (1 due to being leaky), 0 skipped\n", Fate::Caught),
        (
            "     Summary [  10.1s] 9 tests run: 5 passed, 2 failed (1 due to being leaky), 2 timed out, 0 skipped\n",
            Fate::Caught,
        ),
        (
            "     Summary [   2.1s] 9 tests run: 7 passed, 1 failed (1 due to being leaky), 1 exec failed, 0 skipped\n",
            Fate::Unstarted,
        ),
        ("     Summary [   2.1s] 9 tests run: 8 passed (1 leaky), 1 failed, 0 skipped\n", Fate::Caught),
        ("error: creating test list timed out\n", Fate::Unstarted),
        ("", Fate::Unstarted),
        (UNSTARTED_RUN, Fate::Unstarted),
        ("     Summary [   2.1s] 3/845 tests run: 3 passed, 0 skipped\n", Fate::Unstarted),
        ("     Summary [   2.1s] 9 tests run: 7 passed, 1 failed, 1 exec failed, 0 skipped\n", Fate::Caught),
    ];
    for (log, fate) in cases {
        let folder = tempdir()?;
        report(folder.path(), &[Ended { line: "one", summary: CAUGHT }])?;
        put(folder.path(), "target/mutants.out/log/CaughtMutant.log", log)?;
        assert_eq!(mutations::fates(folder.path())?, BTreeMap::from([("one".to_owned(), fate)]), "{log}");
    }
    Ok(())
}

#[test]
fn the_report_tells_what_came_of_each_mutant_and_nothing_of_the_tests_before_them() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let ends = [CAUGHT, MISSED, TIMED_OUT, "Failure", "Success"].map(|summary| Ended { line: summary, summary });
    report(root, &ends)?;
    let fates = mutations::fates(root)?;
    let expected = [(CAUGHT, Fate::Caught), (MISSED, Fate::Survived), (TIMED_OUT, Fate::Survived)];
    assert_eq!(fates, expected.map(|(line, fate)| (line.to_owned(), fate)).into());
    report(root, &[Ended { line: "one", summary: UNVIABLE }])?;
    let unread = failure(fs::read(root.join("target/mutants.out").join(logged(UNVIABLE))));
    assert_eq!(failure(mutations::fates(root)), unread);
    put(root, "target/mutants.out/outcomes.json", "{}")?;
    assert_eq!(mutations::fates(root)?, BTreeMap::new());
    put(root, "target/mutants.out/outcomes.json", "no report")?;
    assert_eq!(mutations::fates(root).map_err(|error| error.kind()), Err(io::ErrorKind::InvalidData));
    Ok(())
}

#[test]
fn the_real_mutation_tool_lists_the_mutants_of_a_file_and_says_why_it_cannot() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let files = ["src/lib.rs".to_owned()];
    let said = failure(mutations::listing(root, &files));
    assert!(said.starts_with("ERROR cargo locate-project failed: error: could not find `Cargo.toml`"), "{said}");
    put(root, "Cargo.toml", "[package]\nname = \"one\"\nversion = \"0.0.0\"\nedition = \"2024\"\n")?;
    put(root, "src/lib.rs", "mod more;\npub fn one() -> bool {\n    true\n}\n")?;
    put(root, "src/more.rs", "pub fn two() -> bool {\n    true\n}\n")?;
    assert_eq!(mutations::listing(root, &files)?, "src/lib.rs:3:5: replace one -> bool with false\n");
    let all: BTreeSet<String> = mutations::listing(root, &[])?.lines().map(str::to_owned).collect();
    assert_eq!(all.len(), 2);
    Ok(())
}
