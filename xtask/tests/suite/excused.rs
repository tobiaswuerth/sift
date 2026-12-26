use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::Path;

use tempfile::tempdir;
use xtask::excused::{self, Excused};
use xtask::ledger::{self, Known};
use xtask::mutations::{self, Selection};
use xtask::proof;
use xtask::seal::hashed;
use xtask::tries::Tool;
use xtask::{sources, syntax};

use crate::mutations::{CAUGHT, Ended, MISSED, TIMED_OUT, UNVIABLE, caught, ended, listed, report, tool};
use crate::proof::{adopted, ledger as ledger_text};
use crate::{Heard, Tested, fail, heard, pass, put};

const CODE: &str = "fn alpha() {}\nfn beta() {}\n";
const MUTANT: &str = "replace alpha with ()";
const LINE: &str = "crates/one/src/lib.rs:1:5: replace alpha with ()";
const SURVIVED: &str = "mutants survived: add the test that tells each from the original";
const RECORDED: &str = "recorded as proven: 1 of 2 functions; the others stay owed";
const UNADOPTED: &str = "has no ledger: where it had one, the reviewer restores its file under proof/ledger/ from git, and where it is new, adopts it with `cargo xtask adopt PACKAGE`";

const fn alpha(hash: &'static str) -> Excused {
    Excused {
        package: "crates/one",
        key: "src/lib.rs alpha",
        hash,
        mutant: MUTANT,
        occurrence: 1,
        reason: "only a crash shows it",
    }
}

fn current() -> &'static str {
    hashed(b"fnalpha(){}").leak()
}

fn proving(root: &Path, excused: &[Excused], survivors: &[Ended<'_>]) -> Heard {
    let mutate = |at: &Path, selection: &Selection| ended(at, selection, survivors);
    heard(|say| proof::prove(&Tool { excused, ..tool(root, &mutate) }, "crates/one", say))
}

const fn missed(line: &str) -> Ended<'_> {
    Ended { line, summary: MISSED }
}

fn known(root: &Path) -> io::Result<Vec<Known>> {
    let sources = sources::read(root)?;
    Ok(ledger::known(&syntax::parse(&sources).parsed))
}

fn first_hash(known: &[Known]) -> &'static str {
    known.first().map_or("", |one| one.hash.clone().leak())
}

const TWICE: &str = "fn alpha(a: u8, b: u8) -> bool {\n    a > 1 && b > 2\n}\nfn beta() {}\n";
const EQUAL: &str = "crates/one/src/lib.rs:2:16: replace > with >= in alpha\ncrates/one/src/lib.rs:2:7: replace > with >= in alpha\ncrates/one/src/lib.rs:4:5: replace beta with ()\n";

#[test]
fn an_entry_means_the_mutant_of_its_text_and_its_occurrence_in_its_function() -> Tested {
    let folder = tempdir()?;
    adopted(folder.path(), TWICE)?;
    let known = known(folder.path())?;
    let chosen: Vec<&Known> = known.iter().collect();
    let found = mutations::gathered(&chosen, EQUAL)?;
    let hash = first_hash(&known);
    let equal = |occurrence: usize| Excused { mutant: "replace > with >= in alpha", occurrence, ..alpha(hash) };
    let entries = [equal(1), equal(2), equal(3), equal(0), alpha(hash), equal(1)];
    let expected = excused::expected(&chosen, &found, &entries);
    let lines: Vec<Option<&str>> = expected.iter().map(|one| one.line).collect();
    let first = Some("crates/one/src/lib.rs:2:7: replace > with >= in alpha");
    let second = Some("crates/one/src/lib.rs:2:16: replace > with >= in alpha");
    assert_eq!(lines, [first, second, None, None, None, first]);
    assert!(expected.iter().all(|one| one.one.key == "src/lib.rs alpha"));
    assert_eq!(excused::expected(&chosen, &found, &[Excused { hash: "older", ..equal(1) }]).len(), 0);
    let others: Vec<&Known> = known.iter().skip(1).collect();
    assert_eq!(excused::expected(&others, &found, &[equal(1)]).len(), 0);
    Ok(())
}

#[test]
fn an_entry_of_one_twin_counts_no_mutant_of_the_other() -> Tested {
    let folder = tempdir()?;
    adopted(folder.path(), "#[cfg(unix)]\nfn told() {}\n#[cfg(windows)]\nfn told() {}\n")?;
    let known = known(folder.path())?;
    let chosen: Vec<&Known> = known.iter().collect();
    let listing = listed(folder.path(), &["crates/one/src/lib.rs".to_owned()])?;
    let found = mutations::gathered(&chosen, &listing)?;
    let hash = known.last().map_or("", |one| one.hash.clone().leak());
    let second = [Excused { key: "src/lib.rs told#2", mutant: "replace told with ()", ..alpha(hash) }];
    let lines: Vec<Option<&str>> = excused::expected(&chosen, &found, &second).iter().map(|one| one.line).collect();
    assert_eq!(lines, [Some("crates/one/src/lib.rs:4:5: replace told with ()")]);
    Ok(())
}

#[test]
fn of_two_equal_mutants_only_the_excused_one_may_survive() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, TWICE)?;
    let hash = first_hash(&known(root)?);
    let entry = [Excused { mutant: "replace > with >= in alpha", ..alpha(hash) }];
    let mut lines = EQUAL.lines();
    let (second, first) = (lines.next().unwrap_or_default(), lines.next().unwrap_or_default());
    let list = |_: &Path, _: &[String]| Ok(EQUAL.to_owned());
    let proving = |survivor: &str| {
        let summary = |line: &str| if line == survivor { MISSED } else { CAUGHT };
        let ends = || EQUAL.lines().map(|line| Ended { line, summary: summary(line) }).collect::<Vec<_>>();
        let mutate = |at: &Path, _: &Selection| report(at, &ends()).map(|()| 2);
        heard(|say| proof::prove(&Tool { list: &list, excused: &entry, ..tool(root, &mutate) }, "crates/one", say))
    };
    let stale = "crates/one/src/lib.rs: `replace > with >= in alpha` is excused and was caught: remove it from \
                 xtask/src/excused.rs";
    assert_eq!(proving(second), fail(&["2 functions are mutated", second, SURVIVED, stale, RECORDED]));
    assert_eq!(proving(first), pass(&["1 functions are mutated"]));
    Ok(())
}

#[test]
fn a_survivor_excused_for_the_function_as_it_stands_passes_and_is_recorded() -> Tested {
    for summary in [MISSED, TIMED_OUT] {
        let folder = tempdir()?;
        let root = folder.path();
        adopted(root, CODE)?;
        let ends = [Ended { line: LINE, summary }];
        assert_eq!(proving(root, &[alpha(current())], &ends), pass(&["2 functions are mutated"]));
        assert_eq!(ledger_text(root)?.matches('~').count(), 2);
    }
    Ok(())
}

#[test]
fn a_survivor_beside_the_excused_one_fails_and_is_named() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, CODE)?;
    let other = "crates/one/src/lib.rs:2:5: replace beta with ()";
    let said = fail(&["2 functions are mutated", other, SURVIVED, RECORDED]);
    assert_eq!(proving(root, &[alpha(current())], &[missed(LINE), missed(other)]), said);
    assert_eq!(ledger_text(root)?.matches('~').count(), 3);
    Ok(())
}

#[test]
fn an_entry_for_the_function_as_it_was_excuses_nothing() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, CODE)?;
    assert_eq!(
        proving(root, &[alpha("an older hash")], &[missed(LINE)]),
        fail(&["2 functions are mutated", LINE, SURVIVED, RECORDED])
    );
    Ok(())
}

#[test]
fn an_excused_mutant_that_is_caught_or_that_the_function_does_not_hold_fails_until_its_entry_is_mended() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, CODE)?;
    let stale =
        format!("crates/one/src/lib.rs: `{MUTANT}` is excused and was caught: remove it from xtask/src/excused.rs");
    assert_eq!(proving(root, &[alpha(current())], &[]), fail(&["2 functions are mutated", stale.as_str(), RECORDED]));
    let unknown = format!(
        "crates/one/src/lib.rs: `{MUTANT}` is excused and names no mutant of its function: correct its text or its \
         occurrence in xtask/src/excused.rs"
    );
    let second = Excused { occurrence: 2, ..alpha(current()) };
    assert_eq!(proving(root, &[second], &[]), fail(&["1 functions are mutated", unknown.as_str()]));
    assert_eq!(ledger_text(root)?.matches('~').count(), 3);
    assert_eq!(proving(root, &[], &[]), pass(&["1 functions are mutated"]));
    Ok(())
}

#[test]
fn an_excused_mutant_that_never_ran_leaves_its_function_owed_and_one_the_compiler_refuses_is_stale() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, CODE)?;
    put(root, "target/mutants.out/log/Unviable.log", "error: no Default\n --> crates/one/src/lib.rs:1:5\n")?;
    let untried = "mutants have no outcome in the report, or their tests could not be started: the functions that hold them stay as they were";
    let ended = |summary| proving(root, &[alpha(current())], &[Ended { line: LINE, summary }]);
    assert_eq!(ended("Failure"), fail(&["2 functions are mutated", LINE, untried, RECORDED]));
    let stale =
        format!("crates/one/src/lib.rs: `{MUTANT}` is excused and was caught: remove it from xtask/src/excused.rs");
    assert_eq!(ended(UNVIABLE), fail(&["1 functions are mutated", stale.as_str()]));
    assert_eq!(ledger_text(root)?.matches('~').count(), 3);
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
            "xtask/src/excused.rs: crates/one src/gone.rs alpha names no function: remove the entry".to_owned(),
            changed,
            "xtask/src/excused.rs: crates/one src/lib.rs alpha is excused without a reason: say why no test can tell \
             the mutant"
                .to_owned(),
        ]
    );
    Ok(())
}

#[test]
fn an_entry_of_a_package_that_is_gone_is_named_in_the_workspace_that_holds_the_table() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, CODE)?;
    let gone = [Excused { package: "crates/gone", ..alpha(current()) }];
    assert_eq!(excused::faults(&known(root)?, &gone), Vec::<String>::new());
    put(root, "xtask/src/excused.rs", "fn names() {}")?;
    let said = "xtask/src/excused.rs: crates/gone src/lib.rs alpha names no function: remove the entry";
    assert_eq!(excused::faults(&known(root)?, &gone), [said]);
    Ok(())
}

#[test]
fn the_proof_of_named_packages_leaves_the_others_and_the_inherited_debt_alone() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, CODE)?;
    put(root, "xtask/src/lib.rs", "fn tool() {}")?;
    let seen = RefCell::new(Vec::new());
    let caught = |at: &Path, selection: &Selection| {
        seen.borrow_mut().push(selection.pattern.clone());
        caught(at, selection)
    };
    let tool = tool(root, &caught);
    let unadopted = format!("xtask {UNADOPTED}");
    assert_eq!(heard(|say| proof::mutants(&tool, &[], say)), fail(&[unadopted.as_str()]));
    assert_eq!(heard(|say| proof::attack(root, &[], say)), fail(&[unadopted.as_str()]));
    assert_eq!(heard(|say| proof::mutants(&tool, &["xtask"], say)), fail(&[unadopted.as_str()]));
    let idle = "crates/one: 2 functions, and none owes its mutants";
    assert_eq!(heard(|say| proof::mutants(&tool, &["crates/one"], say)), pass(&[idle]));
    assert_eq!(heard(|say| proof::attack(root, &["crates/one"], say)), pass(&[]));
    assert_eq!(seen.borrow().len(), 0);
    put(root, "crates/one/src/lib.rs", "fn alpha() { let a = 1; }\nfn beta() {}\n")?;
    assert!(!heard(|say| proof::attack(root, &["crates/one"], say)).green);
    assert_eq!(heard(|say| proof::mutants(&tool, &["crates/one"], say)), pass(&["1 functions are mutated"]));
    assert_eq!(*seen.borrow(), [r"^(?:crates/one/src/lib\.rs:(?:1)):"]);
    put(root, "proof/ledger/xtask.txt", "- - src/lib.rs gone\n")?;
    put(root, "crates/one/src/lib.rs", CODE)?;
    assert!(heard(|say| proof::mutants(&tool, &["crates/one"], say)).green);
    assert_eq!(fs::read_to_string(root.join("proof/ledger/xtask.txt"))?, "- - src/lib.rs gone\n");
    Ok(())
}
