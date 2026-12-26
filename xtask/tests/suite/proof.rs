use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::Path;

use tempfile::tempdir;
use xtask::attests::{self, Attack};
use xtask::ledger::ADOPTED;
use xtask::mutations::Selection;
use xtask::proof;
use xtask::seal::hashed;
use xtask::sources;

use crate::mutations::{Ended, MISSED, TIMED_OUT, caught, ended, tool};
use crate::{Heard, Tested, fail, failure, heard, pass, put};

const UNADOPTED: &str = "has no ledger: where it had one, the reviewer restores its file under proof/ledger/ from git, and where it is new, adopts it with `cargo xtask adopt PACKAGE`";

pub(crate) fn hash_of(text: &str) -> String {
    hashed(text.as_bytes())
}

pub(crate) fn project(root: &Path, code: &str) -> io::Result<()> {
    crate::repository(root)?;
    put(root, "crates/one/src/lib.rs", code)?;
    put(root, "xtask/src/lib.rs", "")
}

pub(crate) fn ledger(root: &Path) -> io::Result<String> {
    fs::read_to_string(root.join("proof/ledger/one.txt"))
}

pub(crate) fn adopted(root: &Path, code: &str) -> io::Result<()> {
    project(root, code)?;
    if heard(|say| proof::adopt(root, "crates/one", say)).green {
        return Ok(());
    }
    Err(io::Error::other("the adoption failed"))
}

pub(crate) fn mutating(root: &Path, mutate: &dyn Fn(&Path, &Selection) -> io::Result<i32>) -> Heard {
    heard(|say| proof::mutants(&tool(root, mutate), &[], say))
}

pub(super) const fn attacked<'a>(package: &'a str, by: &'a str) -> Attack<'a> {
    Attack { package, by, commit: "HEAD" }
}

#[test]
fn every_command_that_reads_the_sources_names_a_folder_that_cannot_be_read() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let said = format!("the sources under {} cannot be read: {}", root.display(), failure(sources::read(root)));
    let refused = fail(&[said.as_str()]);
    let wrong = |_: &Path, _: &Selection| Ok(2);
    assert_eq!(heard(|say| proof::debt(root, say)), refused);
    assert_eq!(heard(|say| proof::adopt(root, "crates/one", say)), refused);
    assert_eq!(heard(|say| proof::attack(root, &[], say)), refused);
    assert_eq!(heard(|say| attests::attest(root, &attacked("crates/one", "a model"), say)), refused);
    assert_eq!(mutating(root, &wrong), refused);
    assert_eq!(heard(|say| proof::prove(&tool(root, &wrong), "crates/one", say)), refused);
    Ok(())
}

#[test]
fn a_source_that_is_no_rust_is_named_and_stops_the_command() -> Tested {
    let folder = tempdir()?;
    project(folder.path(), "fn (broken) {}")?;
    let named = "crates/one/src/lib.rs:1: this is no Rust: expected identifier";
    assert_eq!(heard(|say| proof::debt(folder.path(), say)), fail(&[named]));
    assert_eq!(heard(|say| proof::attack(folder.path(), &[], say)), fail(&[named]));
    Ok(())
}

#[test]
fn adopting_says_how_many_functions_are_inherited_and_a_second_time_takes_none() -> Tested {
    let folder = tempdir()?;
    project(folder.path(), "fn alpha() {}\nfn beta() {}\n")?;
    let root = folder.path();
    let first = heard(|say| proof::adopt(root, "crates/one", say));
    assert_eq!(first, pass(&["crates/one: 2 functions adopted as inherited"]));
    let alpha = hash_of("fnalpha(){}");
    let beta = hash_of("fnbeta(){}");
    let adopted = format!("~{alpha} ~{alpha} src/lib.rs alpha\n~{beta} ~{beta} src/lib.rs beta\n");
    assert_eq!(ledger(root)?, adopted);
    put(root, "crates/one/src/lib.rs", "fn alpha() {}\nfn beta() {}\nfn gamma() {}\n")?;
    let second = heard(|say| proof::adopt(root, "crates/one", say));
    assert_eq!(second, fail(&[format!("the ledger cannot be written: crates/one {ADOPTED}").as_str()]));
    assert_eq!(ledger(root)?, adopted);
    Ok(())
}

#[test]
fn an_adoption_that_cannot_be_written_says_why() -> Tested {
    let folder = tempdir()?;
    project(folder.path(), "fn alpha() {}")?;
    put(folder.path(), "proof", "a file")?;
    let why = failure(fs::create_dir_all(folder.path().join("proof/ledger")));
    let said = heard(|say| proof::adopt(folder.path(), "crates/one", say));
    assert_eq!(said, fail(&[format!("the ledger cannot be written: {why}").as_str()]));
    Ok(())
}

#[test]
fn the_debt_counts_what_was_never_mutated_or_attacked_per_package() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    project(root, "fn alpha() {}\nfn beta() {}\n")?;
    put(root, "xtask/src/lib.rs", "fn tool() {}")?;
    let before = heard(|say| proof::debt(root, say));
    let tool = format!("xtask {UNADOPTED}");
    let one = format!("crates/one {UNADOPTED}");
    assert_eq!(before, pass(&[one.as_str(), tool.as_str()]));
    assert!(heard(|say| proof::adopt(root, "crates/one", say)).green);
    let after = heard(|say| proof::debt(root, say));
    let inherited = "crates/one: mutants are owed by 0 functions that are new or changed and 2 inherited ones, an \
                     attack by 0 and 2";
    assert_eq!(after, pass(&[inherited, tool.as_str()]));
    Ok(())
}

#[test]
fn a_package_without_a_ledger_cannot_be_mutated_or_attacked() -> Tested {
    let folder = tempdir()?;
    project(folder.path(), "fn alpha() {}")?;
    let said = format!("crates/one {UNADOPTED}");
    let calls = RefCell::new(0_usize);
    let counted = |at: &Path, selection: &Selection| {
        *calls.borrow_mut() += 1;
        caught(at, selection)
    };
    assert_eq!(mutating(folder.path(), &counted), fail(&[said.as_str()]));
    assert_eq!(heard(|say| proof::attack(folder.path(), &[], say)), fail(&[said.as_str()]));
    assert_eq!(*calls.borrow(), 0);
    Ok(())
}

#[test]
fn nothing_changed_mutates_only_inherited_debt_once_and_then_nothing() -> Tested {
    let folder = tempdir()?;
    adopted(folder.path(), "fn alpha() {}")?;
    let calls = RefCell::new(0_usize);
    let counted = |at: &Path, selection: &Selection| {
        *calls.borrow_mut() += 1;
        caught(at, selection)
    };
    assert_eq!(mutating(folder.path(), &counted), pass(&["1 inherited functions are mutated to burn down the debt"]));
    assert_eq!(*calls.borrow(), 1);
    assert_eq!(
        mutating(folder.path(), &counted),
        pass(&["the packages of this tree: 1 functions, and none owes its mutants"])
    );
    assert_eq!(*calls.borrow(), 1);
    Ok(())
}

#[test]
fn changed_and_new_functions_are_mutated_and_recorded_when_every_mutant_is_caught() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\nfn beta() {}\n")?;
    put(root, "crates/one/src/lib.rs", "fn alpha() { let a = 1; }\nfn beta() {}\nfn gamma() {}\n")?;
    put(root, "crates/one/src/more.rs", "fn alpha() { let b = 2; }\n")?;
    let seen = RefCell::new(Vec::new());
    let caught = |at: &Path, selection: &Selection| {
        seen.borrow_mut().push(format!("{} {} {}", at.display(), selection.files.join(","), selection.pattern));
        caught(at, selection)
    };
    assert_eq!(
        mutating(root, &caught),
        pass(&["3 functions are mutated", "1 inherited functions are mutated to burn down the debt"])
    );
    let places = r"^(?:crates/one/src/lib\.rs:(?:1|3)|crates/one/src/more\.rs:(?:1)):";
    let wanted = format!("{} crates/one/src/lib.rs,crates/one/src/more.rs {places}", root.display());
    let burned = format!(r"{} crates/one/src/lib.rs ^(?:crates/one/src/lib\.rs:(?:2)):", root.display());
    assert_eq!(*seen.borrow(), [wanted, burned]);
    let beta = hash_of("fnbeta(){}");
    let old = hash_of("fnalpha(){}");
    let gamma = hash_of("fngamma(){}");
    let alpha = hash_of("fnalpha(){leta=1;}");
    let more = hash_of("fnalpha(){letb=2;}");
    assert_eq!(
        ledger(root)?,
        format!(
            "{alpha} ~{old} src/lib.rs alpha\n{beta} ~{beta} src/lib.rs beta\n{gamma} - src/lib.rs gamma\n{more} - src/more.rs alpha\n"
        )
    );
    assert_eq!(mutating(root, &caught), pass(&["the packages of this tree: 4 functions, and none owes its mutants"]));
    assert_eq!(seen.borrow().len(), 2);
    Ok(())
}

#[test]
fn a_ledger_that_cannot_be_written_after_the_mutants_were_caught_is_a_failure() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}")?;
    put(root, "crates/one/src/lib.rs", "fn alpha() { let a = 1; }")?;
    let blocking = root.join("proof/ledger/one.txt.writing");
    fs::create_dir(&blocking)?;
    let why = failure(fs::write(&blocking, ""));
    let said = fail(&["1 functions are mutated", format!("the ledger cannot be written: {why}").as_str()]);
    assert_eq!(mutating(root, &caught), said);
    Ok(())
}

pub(crate) fn many(count: usize) -> String {
    let lines: Vec<String> = (0..count).map(|number| format!("fn item{number:02}() {{}}\n")).collect();
    lines.concat()
}

#[test]
fn functions_changed_since_the_last_attack_are_listed_thirty_at_most_with_their_count() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, &many(35))?;
    assert_eq!(heard(|say| proof::attack(root, &[], say)), pass(&[]));
    put(root, "crates/one/src/lib.rs", &many(35).replace("{}", "{ let x = 1; }"))?;
    let result = heard(|say| proof::attack(root, &[], say));
    let mut said: Vec<String> = (0..30).map(|number| format!("crates/one src/lib.rs item{number:02}")).collect();
    let advice = "an agent of another model attacks them through the real entry points, then the reviewer records it with `cargo xtask attest PACKAGE BY COMMIT`";
    said.push("and 5 more, not shown".to_owned());
    said.push(format!("35 functions changed since they were last attacked: {advice}"));
    assert_eq!(result, Heard { green: false, said });
    Ok(())
}

#[test]
fn an_attestation_marks_every_function_of_the_package_and_logs_who_attacked() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\nfn beta() {}\n")?;
    put(root, "crates/one/src/lib.rs", "fn alpha() { let a = 1; }\nfn beta() {}\n")?;
    assert!(!heard(|say| proof::attack(root, &[], say)).green);
    crate::snapshot(root)?;
    assert_eq!(heard(|say| attests::attest(root, &attacked("crates/one", "another model"), say)), pass(&[]));
    assert_eq!(heard(|say| proof::attack(root, &[], say)), pass(&[]));
    let beta = hash_of("fnbeta(){}");
    let alpha = hash_of("fnalpha(){leta=1;}");
    let old = hash_of("fnalpha(){}");
    assert_eq!(ledger(root)?, format!("~{old} {alpha} src/lib.rs alpha\n~{beta} {beta} src/lib.rs beta\n"));
    assert!(heard(|say| attests::attest(root, &attacked("crates/one", "a second model"), say)).green);
    let log = fs::read_to_string(root.join("proof/attacks.txt"))?;
    let at = crate::git(root).args(["rev-parse", "HEAD"]).output()?;
    let at = String::from_utf8_lossy(&at.stdout).trim().to_owned();
    assert_eq!(at.len(), 40);
    assert_eq!(
        log,
        format!(
            "crates/one: 2 functions, attacked by another model at {at}\ncrates/one: 2 functions, attacked by a second \
             model at {at}\n"
        )
    );
    Ok(())
}

#[test]
fn an_attestation_says_who_attacked_and_marks_nothing_that_it_cannot_log() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}")?;
    let before = ledger(root)?;
    for by in ["", " "] {
        let said = fail(&["say who attacked: `cargo xtask attest PACKAGE BY COMMIT`"]);
        assert_eq!(heard(|say| attests::attest(root, &attacked("crates/one", by), say)), said);
    }
    crate::snapshot(root)?;
    fs::create_dir_all(root.join("proof/attacks.txt"))?;
    let why = failure(fs::OpenOptions::new().append(true).open(root.join("proof/attacks.txt")));
    let said = format!("proof/attacks.txt cannot be written: {why}");
    assert_eq!(heard(|say| attests::attest(root, &attacked("crates/one", "a model"), say)), fail(&[said.as_str()]));
    assert_eq!(ledger(root)?, before);
    Ok(())
}

#[test]
fn proving_mutates_only_the_inherited_debt_of_the_package_and_clears_it() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\nfn beta() {}\n")?;
    let seen = RefCell::new(Vec::new());
    let caught = |at: &Path, selection: &Selection| {
        seen.borrow_mut().push(selection.pattern.clone());
        caught(at, selection)
    };
    let result = heard(|say| proof::prove(&tool(root, &caught), "crates/one", say));
    assert_eq!(result, pass(&["2 functions are mutated"]));
    assert_eq!(*seen.borrow(), [r"^(?:crates/one/src/lib\.rs:(?:1|2)):"]);
    let alpha = hash_of("fnalpha(){}");
    let beta = hash_of("fnbeta(){}");
    assert_eq!(ledger(root)?, format!("{alpha} ~{alpha} src/lib.rs alpha\n{beta} ~{beta} src/lib.rs beta\n"));
    let again = heard(|say| proof::prove(&tool(root, &caught), "crates/one", say));
    assert_eq!(again, pass(&["crates/one: 2 functions, and none owes its mutants"]));
    assert_eq!(seen.borrow().len(), 1);
    let other = heard(|say| proof::prove(&tool(root, &caught), "crates/other", say));
    assert_eq!(
        other,
        fail(&["crates/other has no functions here: name a package by its folder, as crates/core or xtask"])
    );
    assert_eq!(
        heard(|say| proof::adopt(root, "crates/other", say)),
        fail(&["crates/other has no functions here: name a package by its folder, as crates/core or xtask"])
    );
    assert_eq!(
        heard(|say| attests::attest(root, &attacked("crates/other", "a model"), say)),
        fail(&["crates/other has no functions here: name a package by its folder, as crates/core or xtask"])
    );
    assert!(!root.join("proof/attacks.txt").exists());
    assert!(!root.join("proof/ledger/other.txt").exists());
    Ok(())
}

#[test]
fn proving_a_package_mutates_what_it_owes_beside_what_it_inherited_and_nothing_of_another() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\nfn beta() {}\n")?;
    put(root, "crates/one/src/lib.rs", "fn alpha() { let a = 1; }\nfn beta() {}\nfn gamma() {}\n")?;
    put(root, "crates/two/src/lib.rs", "fn delta() {}\n")?;
    let seen = RefCell::new(Vec::new());
    let caught = |at: &Path, selection: &Selection| {
        seen.borrow_mut().push(format!("{} {}", selection.files.join(","), selection.pattern));
        caught(at, selection)
    };
    let result = heard(|say| proof::prove(&tool(root, &caught), "crates/one", say));
    assert_eq!(result, pass(&["3 functions are mutated"]));
    assert_eq!(*seen.borrow(), [r"crates/one/src/lib.rs ^(?:crates/one/src/lib\.rs:(?:1|2|3)):"]);
    let (alpha, was) = (hash_of("fnalpha(){leta=1;}"), hash_of("fnalpha(){}"));
    let (beta, gamma) = (hash_of("fnbeta(){}"), hash_of("fngamma(){}"));
    let rows = [
        format!("{alpha} ~{was} src/lib.rs alpha\n"),
        format!("{beta} ~{beta} src/lib.rs beta\n"),
        format!("{gamma} - src/lib.rs gamma\n"),
    ];
    assert_eq!(ledger(root)?, rows.concat());
    assert!(!root.join("proof/ledger/two.txt").exists());
    Ok(())
}

#[test]
fn proving_with_surviving_mutants_fails() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}")?;
    let line = "crates/one/src/lib.rs:1:5: replace alpha with ()";
    let survived = |at: &Path, selection: &Selection| ended(at, selection, &[Ended { line, summary: MISSED }]);
    let result = heard(|say| proof::prove(&tool(root, &survived), "crates/one", say));
    let said = "mutants survived: add the test that tells each from the original";
    assert_eq!(result, fail(&["1 functions are mutated", line, said]));
    Ok(())
}

#[test]
fn the_ending_of_the_mutation_tool_is_told_by_its_code() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}")?;
    put(root, "crates/one/src/lib.rs", "fn alpha() { let changed = 1; }")?;
    let unsound = |_: &Path, _: &Selection| Ok(4);
    let said = "the tests fail before anything is mutated: make them pass first";
    assert_eq!(mutating(root, &unsound), fail(&["1 functions are mutated", said]));
    let other = |_: &Path, _: &Selection| Ok(7);
    assert_eq!(mutating(root, &other), fail(&["1 functions are mutated", "cargo mutants ended with code 7"]));
    let absent = |_: &Path, _: &Selection| Err(io::Error::other("no such program"));
    let missing = "cargo mutants did not run: no such program";
    assert_eq!(mutating(root, &absent), fail(&["1 functions are mutated", missing]));
    let line = "crates/one/src/lib.rs:1:5: replace alpha with ()";
    let timed = |at: &Path, selection: &Selection| ended(at, selection, &[Ended { line, summary: TIMED_OUT }]);
    let survived = "mutants survived: add the test that tells each from the original";
    assert_eq!(mutating(root, &timed), fail(&["1 functions are mutated", line, survived]));
    Ok(())
}

#[test]
fn each_run_burns_down_five_inherited_functions_until_none_are_left() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let functions: String = ["ant", "bee", "cat", "dog", "eel", "fox", "gnu"]
        .iter()
        .map(|name| format!("fn {name}() {{}}\n"))
        .collect::<Vec<_>>()
        .concat();
    adopted(root, &functions)?;
    let seen = RefCell::new(Vec::new());
    let caught = |at: &Path, selection: &Selection| {
        seen.borrow_mut().push(selection.pattern.clone());
        caught(at, selection)
    };
    assert_eq!(mutating(root, &caught), pass(&["5 inherited functions are mutated to burn down the debt"]));
    assert_eq!(mutating(root, &caught), pass(&["2 inherited functions are mutated to burn down the debt"]));
    assert_eq!(mutating(root, &caught), pass(&["the packages of this tree: 7 functions, and none owes its mutants"]));
    let burned: Vec<usize> = seen.borrow().iter().map(|pattern| pattern.split('|').count()).collect();
    assert_eq!(burned, [5, 2]);
    assert_eq!(ledger(root)?.matches('~').count(), 7);
    Ok(())
}
