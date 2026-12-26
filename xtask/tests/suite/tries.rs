use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::Path;

use tempfile::tempdir;
use xtask::mutations::Selection;
use xtask::proof;
use xtask::seal::files_print;
use xtask::tries::{MOVED_BENEATH, Tool};

use crate::mutations::{CAUGHT, Ended, LAGGED, LEFT, MISSED, STAYING, UNSTARTED};
use crate::mutations::{caught, copies, ended, listed, report, tool};
use crate::proof::{adopted, hash_of, ledger, many};
use crate::{Heard, Tested, fail, failure, heard, pass, put};

const ALPHA: &str = "crates/one/src/lib.rs:1:5: replace alpha with ()";
const BETA: &str = "crates/one/src/lib.rs:2:5: replace beta with ()";
const SURVIVED: &str = "mutants survived: add the test that tells each from the original";
const UNTRIED: &str = "mutants have no outcome in the report, or their tests could not be started: the functions that \
                       hold them stay as they were";
const AGAIN: &str = "1 mutants met no test that failed, only tests that ran out of time, leaked or were not started, \
                     which a crowded machine does too: they are tried again one at a time";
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
fn a_mutant_whose_tests_were_not_started_is_tried_again_and_stays_owed_where_that_happens_alone_too() -> Tested {
    let cases = [
        (UNSTARTED, CAUGHT, pass(&[ONE, AGAIN]), 1),
        (UNSTARTED, LAGGED, pass(&[ONE, AGAIN]), 1),
        (UNSTARTED, UNSTARTED, fail(&[ONE, AGAIN, ALPHA, UNTRIED]), 2),
        (LAGGED, UNSTARTED, fail(&[ONE, AGAIN, ALPHA, UNTRIED]), 2),
    ];
    for (beside, alone, expected, debt) in cases {
        let folder = tempdir()?;
        let root = folder.path();
        adopted(root, "fn alpha() {}\n")?;
        let mutate = |at: &Path, selection: &Selection| {
            ended(at, selection, &[Ended { line: ALPHA, summary: if selection.alone { alone } else { beside } }])
        };
        assert_eq!(proving(&tool(root, &mutate)), expected, "{beside} {alone}");
        assert_eq!(ledger(root)?.matches('~').count(), debt, "{beside} {alone}");
    }
    Ok(())
}

#[test]
fn only_a_mutant_that_lagged_takes_the_verdict_of_the_second_run_and_its_neighbours_keep_the_first() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\nfn beta() {}\nfn gamma() {}\n")?;
    let beside = "crates/one/src/lib.rs:1:9: delete ! in alpha";
    let caught_first = "crates/one/src/lib.rs:3:9: delete ! in gamma";
    let gamma = "crates/one/src/lib.rs:3:5: replace gamma with ()";
    let list = |_: &Path, _: &[String]| Ok([ALPHA, beside, BETA, gamma, caught_first].join("\n"));
    let seen = RefCell::new(Vec::new());
    let mutate = |at: &Path, selection: &Selection| {
        seen.borrow_mut().push(format!("{} {}", selection.alone, selection.pattern));
        let first = [(ALPHA, LAGGED), (beside, MISSED), (BETA, CAUGHT), (gamma, LAGGED), (caught_first, CAUGHT)];
        let second = [(ALPHA, CAUGHT), (beside, LAGGED), (gamma, LAGGED), (caught_first, MISSED)];
        let ends = if selection.alone { &second[..] } else { &first[..] };
        let ends: Vec<Ended<'_>> = ends.iter().map(|(line, summary)| Ended { line, summary }).collect();
        report(at, &ends).map(|()| 2)
    };
    let again = AGAIN.replacen('1', "2", 1);
    let recorded = "recorded as proven: 2 of 3 functions; the others stay owed";
    let said = ["3 functions are mutated", again.as_str(), beside, SURVIVED, recorded];
    assert_eq!(proving(&Tool { list: &list, ..tool(root, &mutate) }), fail(&said));
    let places = |rows: &str| format!(r"^(?:crates/one/src/lib\.rs:(?:{rows})):");
    assert_eq!(*seen.borrow(), [format!("false {}", places("1|2|3")), format!("true {}", places("1|3"))]);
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
fn a_long_run_is_recorded_part_by_part_and_what_could_not_run_is_mutated_by_the_next() -> Tested {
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
        "part 2 of 2 could not be run: its functions stay owed",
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

type Mutate<'a> = &'a dyn Fn(&Path, &Selection) -> io::Result<i32>;

fn first(selection: &Selection) -> bool {
    !selection.pattern.contains("(?:65)")
}

#[test]
fn a_part_that_cannot_be_run_is_left_owed_and_the_next_one_runs() -> Tested {
    let unsound = |at: &Path, selection: &Selection| if first(selection) { Ok(4) } else { caught(at, selection) };
    let broken = |at: &Path, selection: &Selection| if first(selection) { Ok(70) } else { caught(at, selection) };
    let absent = |at: &Path, selection: &Selection| {
        if first(selection) { Err(io::Error::other("no such program")) } else { caught(at, selection) }
    };
    let line = "crates/one/src/lib.rs:1:5: replace item00 with ()";
    let halved = |at: &Path, selection: &Selection| {
        if selection.alone {
            return Ok(4);
        }
        let lagging = [Ended { line, summary: LAGGED }];
        ended(at, selection, if first(selection) { &lagging } else { &[] })
    };
    let tests = "the tests fail before anything is mutated: make them pass first";
    let cases: [(Mutate<'_>, &[&str]); 4] = [
        (&unsound, &[tests]),
        (&broken, &["cargo mutants ended with code 70"]),
        (&absent, &["cargo mutants did not run: no such program"]),
        (&halved, &[AGAIN, tests]),
    ];
    for (mutate, why) in cases {
        let folder = tempdir()?;
        let root = folder.path();
        adopted(root, &many(65))?;
        let begun = ["65 functions are mutated", "part 1 of 2: 64 functions"];
        let ended = [
            "part 1 of 2 could not be run: its functions stay owed",
            "part 2 of 2: 1 functions",
            "recorded as proven: 1 of 65 functions; the others stay owed",
        ];
        assert_eq!(proving(&tool(root, mutate)), fail(&[&begun[..], why, &ended].concat()));
        assert_eq!(ledger(root)?.lines().filter(|row| row.starts_with('~')).count(), 64);
    }
    Ok(())
}

#[test]
fn a_part_whose_mutants_cannot_be_listed_is_left_owed_and_the_next_one_runs() -> Tested {
    for unlisted in [Err("no answer"), Ok("elsewhere.rs:1:1: gone")] {
        let folder = tempdir()?;
        let root = folder.path();
        adopted(root, &many(65))?;
        let asked = RefCell::new(0_usize);
        let list = |at: &Path, files: &[String]| {
            *asked.borrow_mut() += 1;
            if *asked.borrow() == 1 {
                return unlisted.map(str::to_owned).map_err(io::Error::other);
            }
            listed(at, files)
        };
        let heard = proving(&Tool { list: &list, ..tool(root, &caught) });
        let fault = unlisted.map_or_else(str::to_owned, |line| format!("`{line}` names no place in the chosen files"));
        let said = [
            "65 functions are mutated",
            "part 1 of 2: 64 functions",
            &format!("the mutants that cargo mutants lists cannot be read: {fault}"),
            "part 1 of 2 could not be run: its functions stay owed",
            "part 2 of 2: 1 functions",
            "recorded as proven: 1 of 65 functions; the others stay owed",
        ];
        assert_eq!(heard, fail(&said));
    }
    Ok(())
}

#[test]
fn a_tree_that_changes_while_a_part_fails_ends_the_run() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    adopted(root, &many(65))?;
    let failing = |at: &Path, _: &Selection| put(at, "crates/one/tests/half.rs", "fn beside() {}\n").map(|()| 4);
    let said = [
        "65 functions are mutated",
        "part 1 of 2: 64 functions",
        "the tests fail before anything is mutated: make them pass first",
        MOVED_BENEATH,
    ];
    assert_eq!(proving(&Tool { print: &files_print, ..tool(root, &failing) }), fail(&said));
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
fn a_function_that_moved_between_two_parts_ends_the_run_and_is_not_mutated_by_its_old_place() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, &many(129))?;
    let shifting = |at: &Path, selection: &Selection| {
        let code = caught(at, selection)?;
        put(at, "crates/one/src/lib.rs", &format!("\n{}", many(129)))?;
        Ok(code)
    };
    let said = [
        "129 functions are mutated",
        "part 1 of 3: 64 functions",
        "part 2 of 3: 64 functions",
        MOVED_BENEATH,
        "recorded as proven: 64 of 129 functions; the others stay owed",
    ];
    assert_eq!(proving(&tool(root, &shifting)), fail(&said));
    Ok(())
}

#[test]
fn a_tree_that_cannot_be_read_before_or_after_its_mutants_ran_ends_the_run() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, &many(65))?;
    let before = ledger(root)?;
    for readings in [0_usize, 1] {
        let left = RefCell::new(readings);
        let print = |_: &Path| {
            let more = left.borrow().checked_sub(1).ok_or_else(|| io::Error::other("no repository"))?;
            left.replace(more);
            Ok(String::new())
        };
        let begun = ["65 functions are mutated", "part 1 of 2: 64 functions"];
        let unread = "the tree whose mutants run cannot be read: no repository";
        assert_eq!(proving(&Tool { print: &print, ..tool(root, &caught) }), fail(&[&begun[..], &[unread]].concat()));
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

#[test]
fn the_copies_of_a_mutation_run_lie_in_a_folder_that_is_made_empty_for_it_and_gone_after_it() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\n")?;
    let place = copies(root);
    put(&place, "cargo-mutants-killed.tmp/src/lib.rs", "left by a killed run")?;
    let met = RefCell::new(Vec::new());
    let mutate = |at: &Path, selection: &Selection| {
        met.borrow_mut().push(fs::read_dir(&place)?.count());
        put(&place, "cargo-mutants-own.tmp/src/lib.rs", "a copy")?;
        ended(at, selection, &[Ended { line: ALPHA, summary: LAGGED }])
    };
    assert_eq!(proving(&tool(root, &mutate)), pass(&[ONE, AGAIN]));
    assert_eq!(*met.borrow(), [0, 0]);
    assert!(!place.exists());
    let broken = |_: &Path, _: &Selection| {
        put(&place, "cargo-mutants-own.tmp/src/lib.rs", "a copy")?;
        Err(io::Error::other("no such program"))
    };
    put(root, "crates/one/src/lib.rs", "fn beta() {}\n")?;
    assert_eq!(proving(&tool(root, &broken)), fail(&[ONE, "cargo mutants did not run: no such program"]));
    assert!(!place.exists());
    Ok(())
}

#[test]
fn a_folder_of_copies_that_cannot_be_made_stops_a_run_and_one_that_cannot_be_cleared_after_it_loses_nothing() -> Tested
{
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\n")?;
    let place = copies(root);
    fs::write(&place, "a file where the copies go")?;
    let why = failure(fs::remove_dir_all(&place));
    let uncleared = format!("{} could not be cleared: {why}", place.display());
    let never = |_: &Path, _: &Selection| Err(io::Error::other("the tool was started"));
    let stays = format!("{STAYING}: {uncleared}");
    let stopped = format!("cargo mutants did not run: {}", failure(fs::create_dir_all(&place)));
    assert_eq!(proving(&tool(root, &never)), fail(&[ONE, stays.as_str(), stopped.as_str()]));
    fs::remove_file(&place)?;
    let leaving = |at: &Path, selection: &Selection| {
        fs::remove_dir(&place)?;
        fs::write(&place, "a file where the copies went")?;
        caught(at, selection)
    };
    let left = format!("{LEFT}: {uncleared}");
    assert_eq!(proving(&tool(root, &leaving)), pass(&[ONE, left.as_str()]));
    fs::remove_file(&place)?;
    Ok(())
}
