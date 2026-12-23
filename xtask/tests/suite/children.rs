use xtask::bans::{self, APART, STARTED, Scope};
use xtask::children::{REPOSITORY_NAMING, REPOSITORY_READERS, TURN_ABOVE, program};
use xtask::paths;

use crate::source;

fn kept_from(name: &str) -> Vec<String> {
    let started = program(name);
    let gone = started.get_envs().filter(|(_, value)| value.is_none());
    let mut names: Vec<String> = gone.map(|(variable, _)| variable.to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

#[test]
fn a_program_the_gate_starts_does_not_learn_which_repository_the_commit_is_in_unless_it_reads_it() {
    let naming = [
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_COMMON_DIR",
        "GIT_CONFIG",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
        "GIT_DIR",
        "GIT_GRAFT_FILE",
        "GIT_IMPLICIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_NO_REPLACE_OBJECTS",
        "GIT_OBJECT_DIRECTORY",
        "GIT_PREFIX",
        "GIT_REPLACE_REF_BASE",
        "GIT_SHALLOW_FILE",
        "GIT_WORK_TREE",
        "SIFT_GATE_TURN",
    ];
    for blind in ["cargo", "rustc", "wsl", "cargo-machete", "/fictional/bin/llvm-cov", "gitleaks-like", "not-git"] {
        assert_eq!(kept_from(blind), naming, "{blind}");
    }
    assert_eq!(REPOSITORY_READERS, ["git", "gitleaks"]);
    for reader in REPOSITORY_READERS {
        assert_eq!(kept_from(reader), [TURN_ABOVE], "{reader}");
    }
    assert_eq!(REPOSITORY_NAMING.len(), 15);
    assert_eq!(program("cargo").get_program(), "cargo");
}

#[test]
fn a_program_the_gate_starts_has_the_telemetry_of_the_model_runtime_turned_off() {
    for name in ["cargo", "git", "wsl"] {
        let started = program(name);
        let silenced = started.get_envs().find(|(variable, _)| *variable == "ORT_DISABLE_TELEMETRY");
        assert_eq!(silenced.and_then(|(_, value)| value), Some("1".as_ref()), "{name}");
    }
}

#[test]
fn a_program_the_gate_starts_builds_with_the_one_compiler_flag_of_the_repository() -> Result<(), std::io::Error> {
    let held = std::fs::read_to_string(crate::real_root().join(".cargo").join("config.toml"))?;
    assert!(held.contains("rustflags = [\"--cfg\", \"mail_parser_checked_str\"]"), "{held}");
    for name in ["cargo", "rustc", "wsl"] {
        let started = program(name);
        let flags = started.get_envs().find(|(variable, _)| *variable == "CARGO_ENCODED_RUSTFLAGS");
        assert_eq!(flags.and_then(|(_, value)| value), Some("--cfg\u{1f}mail_parser_checked_str".as_ref()), "{name}");
    }
    Ok(())
}

#[test]
fn the_gate_starts_a_program_in_one_module_only_under_any_name_an_import_gives() {
    let started = "use std::process::Command;\nfn start() { Command::new(\"cargo\"); }";
    let renamed = "use std::process::Command as Starter;\nfn start() {\n    Starter::new(\"cargo\");\n}";
    let spelled = "fn start() { std::process::Command::new(\"cargo\"); }";
    let typed = "use std::process::Command;\nfn run(command: &mut Command) { command.arg(\"--version\"); }";
    let sources = [
        source("xtask/src/children.rs", started),
        source("xtask/src/coverage.rs", typed),
        source("xtask/src/linux.rs", renamed),
        source("xtask/src/steps.rs", started),
        source("xtask/src/tools.rs", spelled),
        source("xtask/tests/suite/main.rs", started),
    ];
    let trees = xtask::syntax::parse(&sources);
    let expected = [
        format!("xtask/src/linux.rs:3: std::process::Command::new: {STARTED}"),
        format!("xtask/src/steps.rs:2: std::process::Command::new: {STARTED}"),
        format!("xtask/src/tools.rs:1: std::process::Command::new: {STARTED}"),
    ];
    assert_eq!(paths::faults(&trees.parsed, bans::BANS, Scope::Product), expected);
}

#[test]
fn a_test_starts_git_only_through_the_helper_that_keeps_the_commits_repository_from_it() {
    let direct = "fn made(root: &Path) {\n    Command::new(\"git\").arg(\"init\").current_dir(root);\n}";
    let helped = "fn made(root: &Path) {\n    crate::git(root).arg(\"init\");\n    Command::new(\"cargo\");\n}";
    let sources = [
        source("xtask/tests/suite/main.rs", direct),
        source("xtask/tests/suite/private.rs", direct),
        source("xtask/tests/suite/staged.rs", helped),
        source("crates/one/tests/suite/main.rs", direct),
        source("crates/testkit/src/homes.rs", direct),
        source("xtask/src/files.rs", direct),
    ];
    let expected = [
        format!("xtask/tests/suite/private.rs:2: Command::new(\"git\"): {APART}"),
        format!("crates/one/tests/suite/main.rs:2: Command::new(\"git\"): {APART}"),
        format!("crates/testkit/src/homes.rs:2: Command::new(\"git\"): {APART}"),
    ];
    assert_eq!(bans::faults(&sources, bans::TRIAL_BANS, Scope::Trials), expected);
}
