use std::path::Path;

use tempfile::tempdir;
use xtask::proof::Selection;

use crate::proof::{adopted, hash_of, ledger, mutating};
use crate::{Heard, Tested, fail, put};

#[test]
fn surviving_mutants_are_listed_thirty_a_file_and_leave_the_ledger_alone() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}")?;
    put(root, "crates/one/src/lib.rs", "fn alpha() { let a = 1; }")?;
    let before = ledger(root)?;
    let missed: Vec<String> = (1..=31).map(|number| format!("missed {number}\n")).collect();
    put(root, "target/mutants.out/missed.txt", &missed.concat())?;
    put(root, "target/mutants.out/timeout.txt", "slow one\nslow two\n")?;
    let survived = |_: &Path, _: &Selection| Some(2);
    let mut said: Vec<String> = vec!["1 functions are mutated".to_owned()];
    said.extend((1..=30).map(|number| format!("missed {number}")));
    said.extend(["slow one".to_owned(), "slow two".to_owned()]);
    said.push("mutants survived: add the test that tells each from the original".to_owned());
    assert_eq!(mutating(root, &survived), Heard { green: false, said });
    assert_eq!(ledger(root)?, before);
    Ok(())
}

#[test]
fn survivors_without_a_report_are_still_a_failure() -> Tested {
    let folder = tempdir()?;
    adopted(folder.path(), "fn alpha() {}")?;
    put(folder.path(), "crates/one/src/lib.rs", "fn alpha() { let a = 1; }")?;
    let survived = |_: &Path, _: &Selection| Some(2);
    let said = fail(&["1 functions are mutated", "mutants survived: add the test that tells each from the original"]);
    assert_eq!(mutating(folder.path(), &survived), said);
    Ok(())
}

#[test]
fn a_function_whose_mutants_are_all_caught_is_recorded_beside_one_that_keeps_a_survivor() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\nfn beta() {}\nfn gamma() {}\n")?;
    put(root, "crates/one/src/lib.rs", "fn alpha() { let a = 1; }\nfn beta() { let b = 2; }\nfn gamma() {}\n")?;
    put(root, "target/mutants.out/missed.txt", "crates/one/src/lib.rs:2:5: replace beta with ()\n")?;
    put(root, "target/mutants.out/timeout.txt", "crates\\one\\src\\other.rs:1:5: replace alpha with ()\n")?;
    let survived = |_: &Path, _: &Selection| Some(2);
    let said = fail(&[
        "2 functions are mutated",
        "crates/one/src/lib.rs:2:5: replace beta with ()",
        "mutants survived: add the test that tells each from the original",
        "recorded as proven: 1 of 2 functions; the others stay owed",
    ]);
    assert_eq!(mutating(root, &survived), said);
    let (alpha, was_alpha) = (hash_of("fnalpha(){leta=1;}"), hash_of("fnalpha(){}"));
    let (was_beta, gamma) = (hash_of("fnbeta(){}"), hash_of("fngamma(){}"));
    let rows = [
        format!("{alpha} ~{was_alpha} src/lib.rs alpha\n"),
        format!("~{was_beta} ~{was_beta} src/lib.rs beta\n"),
        format!("~{gamma} ~{gamma} src/lib.rs gamma\n"),
    ];
    assert_eq!(ledger(root)?, rows.concat());
    Ok(())
}
