use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::Path;

use tempfile::tempdir;
use xtask::mutations::Selection;
use xtask::proof;
use xtask::seal::files_print;
use xtask::tries::{MOVED_BENEATH, Tool};

use crate::mutations::{CAUGHT, Ended, LAGGED, MISSED, caught, ended, report, tool};
use crate::proof::{adopted, hash_of, ledger, many};
use crate::{Heard, Tested, fail, failure, heard, pass, put};

const ALPHA: &str = "crates/one/src/lib.rs:1:5: replace alpha with ()";
const BETA: &str = "crates/one/src/lib.rs:2:5: replace beta with ()";
const SURVIVED: &str = "mutants survived: add the test that tells each from the original";
const UNTRIED: &str = "mutants have no outcome in the report: the functions that hold them stay as they were";
const AGAIN: &str = "1 mutants met only tests that ran out of time, which a crowded machine does too: they are tried \
                     again one at a time";
const ONE: &str = "1 functions are mutated";
const TWO: &str = "2 functions are mutated";
const LAST: &str = "crates/one/src/lib.rs:65:5: replace item64 with ()";

fn proving(tool: &Tool<'_>) -> Heard {
    heard(|say| proof::prove(tool, "crates/one", say))
}

#[test]
fn a_mutant_that_met_only_tests_out_of_time_is_judged_by_a_run_of_its_own() -> Tested {
    let cases = [
        (MISSED, fail(&[ONE, AGAIN, ALPHA, SURVIVED]), 2),
        (CAUGHT, pass(&[ONE, AGAIN]), 1),
        (LAGGED, pass(&[ONE, AGAIN]), 1),
        ("Failure", fail(&[ONE, AGAIN, ALPHA, UNTRIED]), 2),
    ];
    for (alone, expected, debt) in cases {
        let folder = tempdir()?;
        let root = folder.path();
        adopted(root, "fn alpha() {}\n")?;
        let summary = |selection: &Selection| if selection.alone { alone } else { LAGGED };
        let mutate = |at: &Path, selection: &Selection| {
            ended(at, selection, &[Ended { line: ALPHA, summary: summary(selection) }])
        };
        assert_eq!(proving(&tool(root, &mutate)), expected, "{alone}");
        assert_eq!(ledger(root)?.matches('~').count(), debt, "{alone}");
    }
    Ok(())
}

#[test]
fn only_the_places_that_lagged_run_again_and_their_later_verdicts_replace_the_first() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\nfn beta() {}\nfn gamma() {}\n")?;
    let beside = "crates/one/src/lib.rs:1:9: delete ! in alpha";
    let gamma = "crates/one/src/lib.rs:3:5: replace gamma with ()";
    let list = |_: &Path, _: &[String]| Ok([ALPHA, beside, BETA, gamma].join("\n"));
    let seen = RefCell::new(Vec::new());
    let mutate = |at: &Path, selection: &Selection| {
        seen.borrow_mut().push(format!("{} {}", selection.alone, selection.pattern));
        let first = [(ALPHA, LAGGED), (beside, CAUGHT), (BETA, MISSED), (gamma, CAUGHT)];
        let second = [(ALPHA, CAUGHT), (beside, MISSED)];
        let ends = if selection.alone { &second[..] } else { &first[..] };
        let ends: Vec<Ended<'_>> = ends.iter().map(|(line, summary)| Ended { line, summary }).collect();
        report(at, &ends).map(|()| 2)
    };
    let said = [
        "3 functions are mutated",
        AGAIN,
        beside,
        BETA,
        SURVIVED,
        "recorded as proven: 1 of 3 functions; the others stay owed",
    ];
    assert_eq!(proving(&Tool { list: &list, ..tool(root, &mutate) }), fail(&said));
    let places = |rows: &str| format!(r"^(?:crates/one/src/lib\.rs:(?:{rows})):");
    assert_eq!(*seen.borrow(), [format!("false {}", places("1|2|3")), format!("true {}", places("1"))]);
    Ok(())
}

#[test]
fn a_second_run_that_cannot_be_made_leaves_the_part_unrecorded() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\nfn beta() {}\n")?;
    let before = ledger(root)?;
    let mutate = |at: &Path, selection: &Selection| {
        if selection.alone {
            return Err(io::Error::other("no such program"));
        }
        ended(at, selection, &[Ended { line: ALPHA, summary: LAGGED }])
    };
    let said = fail(&[TWO, AGAIN, "cargo mutants did not run: no such program"]);
    assert_eq!(proving(&tool(root, &mutate)), said);
    assert_eq!(ledger(root)?, before);
    Ok(())
}

#[test]
fn a_long_run_is_recorded_part_by_part_and_a_part_that_cannot_run_ends_it() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, &many(65))?;
    let calls = RefCell::new(0_usize);
    let broken = |at: &Path, selection: &Selection| {
        *calls.borrow_mut() += 1;
        if *calls.borrow() == 2 {
            return Err(io::Error::other("no such program"));
        }
        caught(at, selection)
    };
    let said = [
        "65 functions are mutated",
        "part 1 of 2: 64 functions",
        "part 2 of 2: 1 functions",
        "cargo mutants did not run: no such program",
        "recorded as proven: 64 of 65 functions; the others stay owed",
    ];
    assert_eq!(proving(&tool(root, &broken)), fail(&said));
    let last = hash_of("fnitem64(){}");
    let rows = ledger(root)?;
    assert_eq!(rows.lines().filter(|row| !row.starts_with('~')).count(), 64);
    assert!(rows.contains(&format!("~{last} ~{last} src/lib.rs item64\n")), "{rows}");
    assert_eq!(proving(&tool(root, &broken)), pass(&[ONE]));
    Ok(())
}

#[test]
fn a_run_of_two_parts_is_green_when_each_function_of_both_was_proven() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, &many(65))?;
    let survived = |at: &Path, selection: &Selection| {
        let last = [Ended { line: LAST, summary: MISSED }];
        ended(at, selection, if selection.pattern.contains("(?:65)") { &last } else { &[] })
    };
    let parts = ["65 functions are mutated", "part 1 of 2: 64 functions", "part 2 of 2: 1 functions"];
    let left = [LAST, SURVIVED, "recorded as proven: 64 of 65 functions; the others stay owed"];
    assert_eq!(proving(&tool(root, &survived)), fail(&[parts, left].concat()));
    let other = tempdir()?;
    adopted(other.path(), &many(65))?;
    assert_eq!(proving(&tool(other.path(), &caught)), pass(&parts));
    assert_eq!(ledger(other.path())?.lines().filter(|row| row.starts_with('~')).count(), 0);
    Ok(())
}

#[test]
fn a_tree_that_changes_while_its_mutants_run_has_nothing_of_that_part_recorded() -> Tested {
    for lagging in [false, true] {
        let folder = tempdir()?;
        let root = folder.path();
        crate::repository(root)?;
        adopted(root, "fn alpha() {}\n")?;
        let before = ledger(root)?;
        let moving = |at: &Path, selection: &Selection| {
            if selection.alone == lagging {
                put(at, "crates/one/tests/half.rs", "fn beside() {}\n")?;
            }
            let summary = if lagging { LAGGED } else { CAUGHT };
            ended(at, selection, &[Ended { line: ALPHA, summary }])
        };
        let heard = proving(&Tool { print: &files_print, ..tool(root, &moving) });
        let said = if lagging { fail(&[ONE, AGAIN, MOVED_BENEATH]) } else { fail(&[ONE, MOVED_BENEATH]) };
        assert_eq!((heard, ledger(root)?), (said, before));
        assert_eq!(proving(&Tool { print: &files_print, ..tool(root, &caught) }), pass(&[ONE]));
    }
    Ok(())
}

#[test]
fn a_function_that_moved_between_two_parts_is_not_mutated_by_its_old_place() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, &many(65))?;
    let shifting = |at: &Path, selection: &Selection| {
        let code = caught(at, selection)?;
        put(at, "crates/one/src/lib.rs", &format!("\n{}", many(65)))?;
        Ok(code)
    };
    let said = [
        "65 functions are mutated",
        "part 1 of 2: 64 functions",
        "part 2 of 2: 1 functions",
        MOVED_BENEATH,
        "recorded as proven: 64 of 65 functions; the others stay owed",
    ];
    assert_eq!(proving(&tool(root, &shifting)), fail(&said));
    Ok(())
}

#[test]
fn a_tree_that_cannot_be_read_before_or_after_its_mutants_ran_proves_nothing() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\n")?;
    let before = ledger(root)?;
    for readings in [0_usize, 1] {
        let left = RefCell::new(readings);
        let print = |_: &Path| {
            let more = left.borrow().checked_sub(1).ok_or_else(|| io::Error::other("no repository"))?;
            left.replace(more);
            Ok(String::new())
        };
        let unread = "the tree whose mutants run cannot be read: no repository";
        assert_eq!(proving(&Tool { print: &print, ..tool(root, &caught) }), fail(&[ONE, unread]));
        assert_eq!(ledger(root)?, before);
    }
    Ok(())
}

#[test]
fn a_ledger_that_cannot_be_written_ends_the_run_at_its_part() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, &many(65))?;
    let blocking = root.join("proof/ledger/one.txt.writing");
    fs::create_dir(&blocking)?;
    let why = format!("the ledger cannot be written: {}", failure(fs::write(&blocking, "")));
    let said = ["65 functions are mutated", "part 1 of 2: 64 functions", why.as_str()];
    assert_eq!(proving(&tool(root, &caught)), fail(&said));
    Ok(())
}
