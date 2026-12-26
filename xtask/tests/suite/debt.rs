use std::fs;
use std::io;
use std::path::Path;

use tempfile::tempdir;
use xtask::excused::Excused;
use xtask::mutations::Selection;
use xtask::proof;
use xtask::tries::Tool;

use crate::mutations::{Ended, MISSED, UNVIABLE, caught, ended, tool};
use crate::proof::{adopted, hash_of, ledger, mutating};
use crate::{Tested, fail, failure, heard, pass};

type Mutate<'a> = &'a dyn Fn(&Path, &Selection) -> io::Result<i32>;

const BURNING: &str = "1 inherited functions are mutated to burn down the debt";
const STAYING: &str =
    "mutants of inherited functions survived: they stay debt until a test tells them from the original";

#[test]
fn a_debt_run_that_breaks_or_whose_mutants_are_not_built_fails_the_step() -> Tested {
    let line = "crates/one/src/lib.rs:1:5: replace alpha with ()";
    let unbuilt = |at: &Path, selection: &Selection| ended(at, selection, &[Ended { line, summary: UNVIABLE }]);
    let cases: [(Mutate<'_>, &[&str]); 4] = [
        (&|_, _| Ok(4), &["the tests fail before anything is mutated: make them pass first"]),
        (&|_, _| Ok(1), &["cargo mutants ended with code 1"]),
        (&|_, _| Err(io::Error::other("no such program")), &["cargo mutants did not run: no such program"]),
        (
            &unbuilt,
            &[
                line,
                "mutants were not built and no fault of the compiler says why: their logs lie in \
                 target/mutants.out/log only until the next part or run replaces them, and `cargo xtask prove \
                 PACKAGE` runs what is still owed again and brings them back",
            ],
        ),
    ];
    for (mutate, expected) in cases {
        let folder = tempdir()?;
        let root = folder.path();
        adopted(root, "fn alpha() {}")?;
        crate::put(root, "target/mutants.out/log/Unviable.log", "error: linking failed\n")?;
        let before = ledger(root)?;
        assert_eq!(mutating(root, mutate), fail(&[&[BURNING], expected].concat()));
        assert_eq!(ledger(root)?, before);
    }
    Ok(())
}

#[test]
fn a_survivor_among_the_inherited_functions_stays_debt_and_the_others_are_burned_down() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\nfn beta() {}\n")?;
    let line = "crates/one/src/lib.rs:2:5: replace beta with ()";
    let survived = |at: &Path, selection: &Selection| ended(at, selection, &[Ended { line, summary: MISSED }]);
    let two = "2 inherited functions are mutated to burn down the debt";
    assert_eq!(mutating(root, &survived), pass(&[two, line, STAYING]));
    let (alpha, beta) = (hash_of("fnalpha(){}"), hash_of("fnbeta(){}"));
    let burned = format!("{alpha} ~{alpha} src/lib.rs alpha\n~{beta} ~{beta} src/lib.rs beta\n");
    assert_eq!(ledger(root)?, burned);
    assert_eq!(mutating(root, &survived), pass(&[BURNING, line, STAYING]));
    assert_eq!(ledger(root)?, burned);
    Ok(())
}

#[test]
fn an_excuse_that_no_longer_holds_fails_a_debt_run_and_its_function_stays_debt() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}")?;
    let before = ledger(root)?;
    let hash = hash_of("fnalpha(){}").leak();
    let (package, key, mutant) = ("crates/one", "src/lib.rs alpha", "replace alpha with ()");
    let excused = [Excused { package, key, hash, mutant, occurrence: 1, reason: "only a crash shows it" }];
    let running = Tool { excused: &excused, ..tool(root, &caught) };
    let stale = "crates/one/src/lib.rs: `replace alpha with ()` is excused and was caught: remove it from \
                 xtask/src/excused.rs";
    assert_eq!(heard(|say| proof::mutants(&running, &[], say)), fail(&[BURNING, stale]));
    assert_eq!(ledger(root)?, before);
    Ok(())
}

#[test]
fn a_ledger_that_is_no_text_or_holds_a_broken_line_fails_the_step_and_stays_as_it_was() -> Tested {
    for written in [&[0xff_u8, 0xfe][..], b"~abc ~abc\n"] {
        let folder = tempdir()?;
        let root = folder.path();
        adopted(root, "fn alpha() {}")?;
        let file = root.join("proof/ledger").join("one.txt");
        fs::write(&file, written)?;
        let why = String::from_utf8(written.to_vec()).map_or_else(
            |_| format!("proof/ledger/one.txt: {}: restore the file from git", failure(fs::read_to_string(&file))),
            |_| {
                "proof/ledger/one.txt:1 holds no mutation mark, attack mark and function: restore the file from git"
                    .to_owned()
            },
        );
        let said = format!("the ledger cannot be read: {why}");
        let caught = |_: &Path, _: &Selection| Ok(0);
        assert_eq!(mutating(root, &caught), fail(&[said.as_str()]));
        assert_eq!(heard(|say| proof::attack(root, &[], say)), fail(&[said.as_str()]));
        assert_eq!(heard(|say| proof::debt(root, say)), fail(&[said.as_str()]));
        let proving = tool(root, &caught);
        assert_eq!(heard(|say| proof::prove(&proving, "crates/one", say)), fail(&[said.as_str()]));
        assert_eq!(fs::read(&file)?, written);
    }
    Ok(())
}

#[test]
fn the_debt_counts_what_is_new_or_changed_beside_what_is_inherited() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\nfn beta() {}\n")?;
    let told = |fresh: usize, inherited: usize| {
        format!(
            "crates/one: mutants are owed by {fresh} functions that are new or changed and {inherited} inherited ones, \
             an attack by 3 and 1"
        )
    };
    let grown = "fn alpha() {}\nfn beta() { alpha(); }\nfn gamma() {}\nfn delta() {}\n";
    crate::put(root, "crates/one/src/lib.rs", grown)?;
    assert_eq!(heard(|say| proof::debt(root, say)), pass(&[told(3, 1).as_str()]));
    assert!(mutating(root, &caught).green);
    assert_eq!(heard(|say| proof::debt(root, say)), pass(&[told(0, 0).as_str()]));
    Ok(())
}
