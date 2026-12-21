use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::Path;

use tempfile::tempdir;
use xtask::excused::{self, Excused};
use xtask::ledger::{self, Known};
use xtask::proof::{self, Selection, Tool};
use xtask::seal::hashed;
use xtask::{sources, syntax};

use crate::proof::adopted;
use crate::{Heard, Tested, fail, heard, pass, put};

const CODE: &str = "fn alpha() {}\nfn beta() {}\n";
const MUTANT: &str = "replace alpha with () in alpha";
const SURVIVED: &str = "mutants survived: add the test that tells each from the original";
const RECORDED: &str = "recorded as proven: 1 of 2 functions; the others stay owed";
const UNADOPTED: &str = "has no ledger yet: the reviewer adopts it with `cargo xtask adopt PACKAGE`";

const fn alpha(hash: &'static str) -> Excused {
    Excused { package: "crates/one", key: "src/lib.rs alpha", hash, mutant: MUTANT, reason: "only a crash shows it" }
}

fn current() -> &'static str {
    hashed(b"fnalpha(){}").leak()
}

fn proving(root: &Path, excused: &[Excused], code: i32) -> Heard {
    let mutate = move |_: &Path, _: &Selection| Some(code);
    heard(|say| proof::prove(&Tool { root, mutate: &mutate, excused }, "crates/one", say))
}

fn missed(root: &Path, lines: &str) -> io::Result<()> {
    put(root, "target/mutants.out/missed.txt", lines)
}

fn known(root: &Path) -> io::Result<Vec<Known>> {
    let sources = sources::read(root)?;
    Ok(ledger::known(&syntax::parse(&sources).parsed))
}

#[test]
fn a_report_line_takes_only_the_entry_with_its_path_and_mutant() {
    let mut expected = vec![
        excused::Expected { path: "crates/one/src/a.rs", mutant: "one" },
        excused::Expected { path: "crates/one/src/a.rs", mutant: "two" },
    ];
    assert!(!excused::taken(&mut expected, "crates/one/src/a.rs:9:4: other"));
    assert_eq!(expected.len(), 2);
    assert!(excused::taken(&mut expected, "crates/one/src/a.rs:9:4: two"));
    assert_eq!(expected.len(), 1);
    assert_eq!(expected.first().map(|one| one.mutant), Some("one"));
}

#[test]
fn a_survivor_excused_for_the_function_as_it_stands_passes_and_is_recorded() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, CODE)?;
    missed(root, &format!("crates/one/src/lib.rs:1:14: {MUTANT}\n"))?;
    assert_eq!(proving(root, &[alpha(current())], 2), pass(&["2 functions are mutated"]));
    assert_eq!(fs::read_to_string(root.join("proof/ledger/one.txt"))?.matches('~').count(), 2);
    Ok(())
}

#[test]
fn a_survivor_in_a_timed_out_list_or_under_a_windows_path_is_excused_alike() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, CODE)?;
    put(root, "target/mutants.out/timeout.txt", &format!("crates\\one\\src\\lib.rs:1:14: {MUTANT}\n"))?;
    assert_eq!(proving(root, &[alpha(current())], 3), pass(&["2 functions are mutated"]));
    Ok(())
}

#[test]
fn a_survivor_beside_the_excused_one_fails_and_is_named() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, CODE)?;
    let other = "crates/one/src/lib.rs:2:13: replace beta with () in beta";
    missed(root, &format!("crates/one/src/lib.rs:1:14: {MUTANT}\n{other}\nno place: {MUTANT}\n"))?;
    let unplaced = format!("no place: {MUTANT}");
    let said = fail(&["2 functions are mutated", other, unplaced.as_str(), SURVIVED]);
    assert_eq!(proving(root, &[alpha(current())], 2), said);
    assert_eq!(fs::read_to_string(root.join("proof/ledger/one.txt"))?.matches('~').count(), 4);
    Ok(())
}

#[test]
fn the_same_mutant_surviving_twice_needs_two_entries() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, CODE)?;
    let line = format!("crates/one/src/lib.rs:1:14: {MUTANT}");
    missed(root, &format!("{line}\n{line}\n"))?;
    assert_eq!(
        proving(root, &[alpha(current())], 2),
        fail(&["2 functions are mutated", line.as_str(), SURVIVED, RECORDED])
    );
    assert_eq!(proving(root, &[alpha(current()), alpha(current())], 2), pass(&["1 functions are mutated"]));
    Ok(())
}

#[test]
fn an_entry_for_the_function_as_it_was_excuses_nothing() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, CODE)?;
    let line = format!("crates/one/src/lib.rs:1:14: {MUTANT}");
    missed(root, &format!("{line}\n"))?;
    assert_eq!(
        proving(root, &[alpha("an older hash")], 2),
        fail(&["2 functions are mutated", line.as_str(), SURVIVED, RECORDED])
    );
    Ok(())
}

#[test]
fn an_excused_mutant_that_is_caught_fails_until_its_entry_is_removed() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, CODE)?;
    let stale =
        format!("crates/one/src/lib.rs: `{MUTANT}` is excused and was caught: remove it from xtask/src/excused.rs");
    assert_eq!(proving(root, &[alpha(current())], 0), fail(&["2 functions are mutated", stale.as_str()]));
    assert_eq!(proving(root, &[], 0), pass(&["2 functions are mutated"]));
    Ok(())
}

#[test]
fn the_table_names_an_entry_without_a_function_a_current_hash_or_a_reason() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, CODE)?;
    let known = known(root)?;
    assert_eq!(excused::faults(&known, &[alpha(current())]), Vec::<String>::new());
    let entries = [
        Excused { key: "src/lib.rs gamma", ..alpha(current()) },
        Excused { package: "crates/other", ..alpha(current()) },
        Excused { key: "src/gone.rs alpha", ..alpha(current()) },
        alpha("an older hash"),
        Excused { reason: " ", ..alpha(current()) },
    ];
    let changed = format!(
        "xtask/src/excused.rs: crates/one src/lib.rs alpha changed since its mutant was excused (its hash is now {}): \
         mutate it again, then renew or remove the entry",
        current()
    );
    assert_eq!(
        excused::faults(&known, &entries),
        [
            "xtask/src/excused.rs: crates/one src/lib.rs gamma names no function: remove the entry".to_owned(),
            changed,
            "xtask/src/excused.rs: crates/one src/lib.rs alpha is excused without a reason: say why no test can tell \
             the mutant"
                .to_owned(),
        ]
    );
    Ok(())
}

#[test]
fn the_proof_of_named_packages_leaves_the_others_and_the_inherited_debt_alone() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, CODE)?;
    put(root, "xtask/src/lib.rs", "fn tool() {}")?;
    let seen = RefCell::new(Vec::new());
    let caught = |_: &Path, selection: &Selection| {
        seen.borrow_mut().push(selection.pattern.clone());
        Some(0)
    };
    let tool = Tool { root, mutate: &caught, excused: &[] };
    let unadopted = format!("xtask {UNADOPTED}");
    assert_eq!(heard(|say| proof::mutants(&tool, &[], say)), fail(&[unadopted.as_str()]));
    assert_eq!(heard(|say| proof::attack(root, &[], say)), fail(&[unadopted.as_str()]));
    assert_eq!(heard(|say| proof::mutants(&tool, &["xtask"], say)), fail(&[unadopted.as_str()]));
    assert_eq!(heard(|say| proof::mutants(&tool, &["crates/one"], say)), pass(&[]));
    assert_eq!(heard(|say| proof::attack(root, &["crates/one"], say)), pass(&[]));
    assert_eq!(seen.borrow().len(), 0);
    put(root, "crates/one/src/lib.rs", "fn alpha() { let a = 1; }\nfn beta() {}\n")?;
    assert!(!heard(|say| proof::attack(root, &["crates/one"], say)).green);
    assert_eq!(heard(|say| proof::mutants(&tool, &["crates/one"], say)), pass(&["1 functions are mutated"]));
    assert_eq!(*seen.borrow(), ["(?:replace |in )(?:<impl .+? for )?(?:alpha)\\b"]);
    Ok(())
}
