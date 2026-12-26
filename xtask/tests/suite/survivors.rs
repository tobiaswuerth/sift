use std::fs;
use std::path::Path;

use tempfile::tempdir;
use xtask::attests::{self, Attack};
use xtask::mutations::Selection;
use xtask::proof;
use xtask::tries::Tool;

use crate::mutations::{CAUGHT, Ended, LAGGED, LEFT, MISSED, STAYING, TIMED_OUT, UNVIABLE};
use crate::mutations::{caught, copies, ended, listed, logged, report, tool};
use crate::proof::{adopted, attacked, hash_of, ledger, mutating};
use crate::{Heard, Tested, fail, failure, heard, pass, put};

const SURVIVED: &str = "mutants survived: add the test that tells each from the original";
const UNTRIED: &str = "mutants have no outcome in the report, or their tests could not be started: the functions that \
                       hold them stay as they were";
const UNBUILT: &str = "mutants were not built and no fault of the compiler says why: their logs lie in \
                       target/mutants.out/log only until the next part or run replaces them, and `cargo xtask prove \
                       PACKAGE` runs what is still owed again and brings them back";
const IDLE: &str = "functions have no mutant that runs: the tool finds none in them, or the compiler refuses each";
const ALPHA: &str = "crates/one/src/lib.rs:1:5: replace alpha with ()";
const BETA: &str = "crates/one/src/lib.rs:2:5: replace beta with ()";
const RECORDED: &str = "recorded as proven: 1 of 2 functions; the others stay owed";

#[test]
fn every_surviving_mutant_is_named_however_many_and_the_ledger_is_left_alone() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let code =
        |body: &str| (1..=31).map(|number| format!("fn item{number}() {{{body}}}\n")).collect::<Vec<_>>().concat();
    adopted(root, &code(""))?;
    put(root, "crates/one/src/lib.rs", &code(" let a = 1; "))?;
    let before = ledger(root)?;
    let lines = listed(root, &["crates/one/src/lib.rs".to_owned()])?;
    let summary = |place: usize| if place == 0 { TIMED_OUT } else { MISSED };
    let ends = || lines.lines().enumerate().map(|(place, line)| Ended { line, summary: summary(place) });
    let survived = |at: &Path, selection: &Selection| ended(at, selection, &ends().collect::<Vec<_>>());
    let mut said = vec!["31 functions are mutated".to_owned()];
    said.extend(lines.lines().map(str::to_owned));
    said.push(SURVIVED.to_owned());
    assert_eq!(mutating(root, &survived), Heard { green: false, said });
    assert_eq!(ledger(root)?, before);
    Ok(())
}

#[test]
fn a_run_without_a_report_or_with_a_mutant_it_does_not_tell_of_proves_nothing_of_its_function() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\nfn beta() {}\n")?;
    put(root, "crates/one/src/lib.rs", "fn alpha() { let a = 1; }\nfn beta() { let b = 2; }\n")?;
    let before = ledger(root)?;
    for code in [0, 2, 3] {
        let silent = |_: &Path, _: &Selection| Ok(code);
        let heard = mutating(root, &silent);
        assert!(!heard.green);
        assert!(heard.said.iter().any(|said| said.starts_with("the report of the mutants cannot be read: ")));
    }
    assert_eq!(ledger(root)?, before);
    let short = |at: &Path, _: &Selection| report(at, &[Ended { line: BETA, summary: CAUGHT }]).map(|()| 0);
    assert_eq!(mutating(root, &short), fail(&["2 functions are mutated", ALPHA, UNTRIED, RECORDED]));
    let rows = ledger(root)?;
    assert_eq!(rows.lines().next(), before.lines().next());
    assert!(rows.contains(&format!("{} ~", hash_of("fnbeta(){letb=2;}"))), "{rows}");
    Ok(())
}

#[test]
fn a_mutant_that_was_not_built_proves_its_function_only_where_the_compiler_refused_it() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\nfn beta() {}\n")?;
    put(root, "crates/one/src/lib.rs", "fn alpha() { let a = 1; }\nfn beta() { let b = 2; }\n")?;
    let log = format!("target/mutants.out/{}", logged(UNVIABLE));
    let unviable = |at: &Path, selection: &Selection| ended(at, selection, &[Ended { line: ALPHA, summary: UNVIABLE }]);
    put(root, &log, "error: linking failed\n")?;
    assert_eq!(mutating(root, &unviable), fail(&["2 functions are mutated", ALPHA, UNBUILT, RECORDED]));
    put(root, &log, "error[E0277]: no Default\n --> crates/one/src/lib.rs:1:5\n")?;
    let idle = format!("1 {IDLE}");
    let said = pass(&["1 functions are mutated", "crates/one src/lib.rs alpha", idle.as_str()]);
    assert_eq!(mutating(root, &unviable), said);
    Ok(())
}

#[test]
fn functions_in_which_the_tool_finds_nothing_are_named_and_need_no_run() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\nfn beta() {}\n")?;
    let nothing = |_: &Path, _: &[String]| Ok(String::new());
    let run = |_: &Path, _: &Selection| Ok(1);
    let empty = Tool { list: &nothing, ..tool(root, &run) };
    let idle = format!("2 {IDLE}");
    let said = ["2 functions are mutated", "crates/one src/lib.rs alpha", "crates/one src/lib.rs beta", idle.as_str()];
    assert_eq!(heard(|say| proof::prove(&empty, "crates/one", say)), pass(&said));
    assert_eq!(ledger(root)?.matches('~').count(), 2);
    Ok(())
}

#[test]
fn mutants_that_cannot_be_listed_stop_the_run_with_the_reason() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\n")?;
    let mutate = |_: &Path, _: &Selection| Ok(0);
    let broken = |_: &Path, _: &[String]| Err(std::io::Error::other("no project"));
    let astray = |_: &Path, _: &[String]| Ok("elsewhere.rs:1:1: replace alpha with ()\n".to_owned());
    let unlisted = Tool { list: &broken, ..tool(root, &mutate) };
    let said = "the mutants that cargo mutants lists cannot be read: no project";
    assert_eq!(heard(|say| proof::prove(&unlisted, "crates/one", say)), fail(&["1 functions are mutated", said]));
    let foreign = Tool { list: &astray, ..unlisted };
    let strange = "the mutants that cargo mutants lists cannot be read: `elsewhere.rs:1:1: replace alpha with ()` names no place in the chosen files";
    assert_eq!(heard(|say| proof::prove(&foreign, "crates/one", say)), fail(&["1 functions are mutated", strange]));
    Ok(())
}

#[test]
fn a_row_written_while_the_mutants_ran_is_kept_and_one_of_a_function_that_went_away_is_dropped() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\nfn gone() {}\n")?;
    let beside = |at: &Path, selection: &Selection| {
        let code = caught(at, selection)?;
        put(at, "crates/one/src/lib.rs", "fn alpha() {}\nfn beta() {}\n")?;
        crate::snapshot(at)?;
        let attack = Attack { package: "crates/one", by: "another model", commit: "HEAD" };
        assert!(heard(|say| attests::attest(at, &attack, say)).green);
        Ok(code)
    };
    assert!(heard(|say| proof::prove(&tool(root, &beside), "crates/one", say)).green);
    let (alpha, beta) = (hash_of("fnalpha(){}"), hash_of("fnbeta(){}"));
    assert_eq!(ledger(root)?, format!("{alpha} {alpha} src/lib.rs alpha\n- {beta} src/lib.rs beta\n"));
    let broken = |at: &Path, selection: &Selection| {
        let code = caught(at, selection)?;
        put(at, "crates/one/src/lib.rs", "fn (")?;
        Ok(code)
    };
    assert!(heard(|say| proof::prove(&tool(root, &broken), "crates/one", say)).green);
    assert_eq!(ledger(root)?, format!("{alpha} {alpha} src/lib.rs alpha\n{beta} {beta} src/lib.rs beta\n"));
    Ok(())
}

#[test]
fn a_function_whose_mutants_are_all_caught_is_recorded_beside_one_that_keeps_a_survivor() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\nfn beta() {}\nfn gamma() {}\n")?;
    put(root, "crates/one/src/lib.rs", "fn alpha() { let a = 1; }\nfn beta() { let b = 2; }\nfn gamma() {}\n")?;
    let survived = |at: &Path, selection: &Selection| ended(at, selection, &[Ended { line: BETA, summary: MISSED }]);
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

#[test]
fn an_attestation_is_refused_where_the_package_changed_since_the_attack_or_the_commit_is_unknown() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\n")?;
    crate::snapshot(root)?;
    put(root, "crates/one/src/lib.rs", "fn alpha() { let a = 1; }\n")?;
    put(root, "crates/one/src/fresh.rs", "fn beta() {}\n")?;
    let before = ledger(root)?;
    let changed = heard(|say| attests::attest(root, &attacked("crates/one", "a model"), say));
    assert_eq!(changed, fail(&["crates/one/src/lib.rs", "crates/one/src/fresh.rs", attests::CHANGED_SINCE]));
    let unknown = Attack { package: "crates/one", by: "a model", commit: "no-such-commit" };
    let refused = heard(|say| attests::attest(root, &unknown, say));
    let begun: Vec<Option<&str>> = refused.said.iter().map(|said| said.split(": ").next()).collect();
    assert_eq!(begun, [Some("crates/one cannot be compared with the commit that was attacked")]);
    assert_eq!((ledger(root)?, root.join("proof/attacks.txt").exists()), (before, false));
    Ok(())
}

#[test]
fn an_attestation_names_one_commit_and_refuses_what_is_none() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::proof::adopted(root, "fn alpha() {}\n")?;
    crate::snapshot(root)?;
    for commit in ["no-such-commit", "HEAD:crates"] {
        let attack = Attack { package: "crates/one", by: "a model", commit };
        let refused = heard(|say| attests::attest(root, &attack, say));
        let begun: Vec<&str> = refused.said.iter().filter_map(|said| said.split(':').next()).collect();
        assert_eq!(
            (refused.green, begun),
            (false, vec!["crates/one cannot be compared with the commit that was attacked"])
        );
    }
    assert!(!root.join("proof/attacks.txt").exists());
    Ok(())
}

#[test]
fn copies_that_a_program_still_holds_before_each_run_cost_no_verdict_and_are_said() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    adopted(root, "fn alpha() {}\nfn beta() {}\n")?;
    let place = copies(root);
    put(&place, "cargo-mutants-left.tmp/lib.rs", "held by a program that a test left")?;
    let inside = if cfg!(windows) { "cargo-mutants-left.tmp/lib.rs" } else { "cargo-mutants-left.tmp" };
    let held = crate::unreadable(&place.join(inside))?;
    let uncleared = format!("{} could not be cleared: {}", place.display(), failure(fs::remove_dir_all(&place)));
    let lagging = |at: &Path, selection: &Selection| {
        ended(at, selection, &[Ended { line: ALPHA, summary: if selection.alone { CAUGHT } else { LAGGED } }])
    };
    let again = "1 mutants met no test that failed, only tests that ran out of time, leaked or were not started, \
                 which a crowded machine does too: they are tried again one at a time";
    let (stays, left) = (format!("{STAYING}: {uncleared}"), format!("{LEFT}: {uncleared}"));
    let mutated = "2 inherited functions are mutated to burn down the debt";
    let said = [mutated, stays.as_str(), left.as_str(), again, stays.as_str(), left.as_str()];
    assert_eq!(mutating(root, &lagging), pass(&said));
    assert_eq!(ledger(root)?.matches('~').count(), 2);
    drop(held);
    fs::set_permissions(place.join("cargo-mutants-left.tmp"), fs::metadata(&place)?.permissions())?;
    fs::remove_dir_all(&place)?;
    Ok(())
}
