use std::fs;
use std::path::Path;

use tempfile::tempdir;
use xtask::commands::{USAGE, run};
use xtask::seal;
use xtask::steps::{Check, Gate, Run, Step};

use crate::{Heard, Tested, fail, failure, heard, pass, put};

const VERSION: Run = Run { program: "cargo", arguments: &["--version"], environment: &[] };
const UNKNOWN: Run = Run { program: "cargo", arguments: &["no-such-subcommand-for-the-gate"], environment: &[] };

fn arguments(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn ran(words: &[&str], root: &Path, steps: &[Step]) -> Heard {
    heard(|say| run(&arguments(words), root, &Gate { full: steps, bar: steps }, say))
}

#[test]
fn the_gate_runs_the_steps_named_in_the_order_of_the_list_and_fails_when_one_fails() -> Tested {
    let folder = tempdir()?;
    let steps = [
        Step { name: "passes", check: Check::Command(VERSION) },
        Step { name: "fails", check: Check::Command(UNKNOWN) },
        Step { name: "also", check: Check::Command(VERSION) },
    ];
    assert_eq!(ran(&["gate", "passes"], folder.path(), &steps), pass(&["pass passes"]));
    assert_eq!(ran(&["gate", "also", "passes"], folder.path(), &steps), pass(&["pass passes", "pass also"]));
    assert_eq!(ran(&["gate", "fails"], folder.path(), &steps), fail(&["FAIL fails"]));
    let all = ran(&["gate"], folder.path(), &steps);
    assert_eq!(all, fail(&["pass passes", "FAIL fails", "pass also"]));
    Ok(())
}

#[test]
fn an_unknown_step_a_missing_step_list_or_an_unknown_command_prints_the_usage() -> Tested {
    let folder = tempdir()?;
    let steps = [Step { name: "passes", check: Check::Command(VERSION) }];
    let usage = fail(&[USAGE]);
    for words in [
        &[][..],
        &["gate", "unknown"],
        &["other"],
        &["other", "passes"],
        &["adopt"],
        &["attest", "one"],
        &["debt", "more"],
        &["bar", "more"],
    ] {
        assert_eq!(ran(words, folder.path(), &steps), usage, "{words:?}");
    }
    assert_eq!(ran(&["gate"], folder.path(), &[]), usage);
    Ok(())
}

fn barred(check: fn() -> Check) -> Vec<Step> {
    ["format", "sealed", "dependencies", "unused", "secrets"].iter().map(|name| Step { name, check: check() }).collect()
}

#[test]
fn the_bar_runs_its_steps_once_and_stamps_the_tree() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "AGENTS.md", "a")?;
    seal::seal(root)?;
    let steps = barred(|| Check::Sealed);
    let passed = pass(&["pass format", "pass sealed", "pass dependencies", "pass unused", "pass secrets"]);
    assert_eq!(ran(&["bar"], root, &steps), passed);
    let again = pass(&["pass bar: this tree passed it already"]);
    assert_eq!(ran(&["bar"], root, &steps), again);
    put(root, "docs/page.md", "a change")?;
    assert_eq!(ran(&["bar"], root, &steps), passed);
    assert_eq!(ran(&["bar"], root, &steps), again);
    Ok(())
}

#[test]
fn a_failing_bar_is_not_stamped_and_runs_again() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "AGENTS.md", "a")?;
    let steps = barred(|| Check::Sealed);
    let failed = fail(&[
        "AGENTS.md differs from what was sealed: only the reviewer changes the gate, and seals it with `cargo xtask seal`",
        "FAIL format",
        "AGENTS.md differs from what was sealed: only the reviewer changes the gate, and seals it with `cargo xtask seal`",
        "FAIL sealed",
        "AGENTS.md differs from what was sealed: only the reviewer changes the gate, and seals it with `cargo xtask seal`",
        "FAIL dependencies",
        "AGENTS.md differs from what was sealed: only the reviewer changes the gate, and seals it with `cargo xtask seal`",
        "FAIL unused",
        "AGENTS.md differs from what was sealed: only the reviewer changes the gate, and seals it with `cargo xtask seal`",
        "FAIL secrets",
    ]);
    assert_eq!(ran(&["bar"], root, &steps), failed);
    assert_eq!(ran(&["bar"], root, &steps), failed);
    assert!(!root.join("target/gate-stamp").exists());
    Ok(())
}

#[test]
fn a_bar_that_passed_but_could_not_be_stamped_still_passes_and_says_so() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "target", "a file where the folder should be")?;
    let steps = [
        Step { name: "format", check: Check::Command(VERSION) },
        Step { name: "sealed", check: Check::Sealed },
        Step { name: "dependencies", check: Check::Command(VERSION) },
        Step { name: "unused", check: Check::Command(VERSION) },
        Step { name: "secrets", check: Check::Command(VERSION) },
    ];
    let why = failure(fs::create_dir_all(root.join("target")));
    let said = format!("the pass could not be stamped: {why}");
    let result = ran(&["bar"], root, &steps);
    assert!(result.green);
    assert_eq!(result.said.last().map(String::as_str), Some(said.as_str()));
    Ok(())
}

#[test]
fn the_seal_command_writes_the_seal_and_names_a_failure() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "AGENTS.md", "a")?;
    assert_eq!(ran(&["seal"], root, &[]), pass(&[]));
    assert_eq!(fs::read_to_string(root.join(seal::SEAL))?, format!("{:016x} AGENTS.md\n", seal::hashed(b"a")));
    fs::remove_dir_all(root.join("proof"))?;
    put(root, "proof", "a file")?;
    let why = failure(fs::create_dir_all(root.join("proof")));
    assert_eq!(ran(&["seal"], root, &[]), fail(&[format!("the seal could not be written: {why}").as_str()]));
    Ok(())
}

#[test]
fn the_ledger_commands_reach_the_proof_module() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "crates/one/src/lib.rs", "fn alpha() {}\n")?;
    put(root, "xtask/src/lib.rs", "")?;
    let unadopted = "crates/one has no ledger yet: the reviewer adopts it with `cargo xtask adopt PACKAGE`";
    assert_eq!(ran(&["debt"], root, &[]), pass(&[unadopted]));
    assert_eq!(ran(&["adopt", "crates/one"], root, &[]), pass(&["crates/one: 1 functions adopted as inherited"]));
    assert_eq!(ran(&["debt"], root, &[]), pass(&["crates/one: 1 functions never mutated, 1 never attacked"]));
    assert_eq!(
        ran(&["prove", "crates/other"], root, &[]),
        fail(&["crates/other has no functions here: name a package by its folder, as crates/core or xtask"])
    );
    assert_eq!(ran(&["attest", "crates/one", "a model"], root, &[]), pass(&[]));
    assert_eq!(ran(&["debt"], root, &[]), pass(&["crates/one: 1 functions never mutated, 0 never attacked"]));
    Ok(())
}
