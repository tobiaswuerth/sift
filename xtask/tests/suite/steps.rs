use std::fs;
use std::process::Command;

use tempfile::tempdir;
use xtask::processes::{EnvPair, GUARD_HOME, Run};
use xtask::seal;
use xtask::steps::{BAR, Check, GATE, Gate, STEPS, Step, Told};

use crate::{Heard, Tested, fail, failure, heard, pass, put};

pub(crate) const NO_ENVIRONMENT: &[EnvPair] = &[];
const BROKEN_TOOLCHAIN: &[EnvPair] = &[EnvPair { name: "RUSTUP_TOOLCHAIN", value: "no-such-toolchain-for-the-gate" }];

pub(crate) const fn cargo(arguments: &'static [&'static str], environment: &'static [EnvPair]) -> Run {
    Run { program: "cargo", arguments, environment, packages: &[] }
}

pub(crate) fn passed(step: &Step, root: &std::path::Path) -> Heard {
    heard(|say| step.passed(root, say))
}

#[test]
fn a_command_step_passes_when_the_program_succeeds_and_fails_when_it_does_not() -> Tested {
    let folder = tempdir()?;
    let version = Step { name: "version", check: Check::Command(cargo(&["--version"], NO_ENVIRONMENT)) };
    let unknown =
        Step { name: "unknown", check: Check::Command(cargo(&["no-such-subcommand-for-the-gate"], NO_ENVIRONMENT)) };
    assert_eq!(passed(&version, folder.path()), pass(&[]));
    assert_eq!(passed(&unknown, folder.path()), fail(&[]));
    Ok(())
}

#[test]
fn the_environment_of_a_step_reaches_its_program() -> Tested {
    let folder = tempdir()?;
    let step = Step { name: "broken", check: Check::Command(cargo(&["--version"], BROKEN_TOOLCHAIN)) };
    assert_eq!(passed(&step, folder.path()), fail(&[]));
    Ok(())
}

#[test]
fn a_program_that_does_not_start_is_named_with_the_reason() -> Tested {
    let folder = tempdir()?;
    let run =
        Run { program: "no-such-program-for-the-gate", arguments: &[], environment: NO_ENVIRONMENT, packages: &[] };
    let why = failure(Command::new(run.program).status());
    let step = Step { name: "absent", check: Check::Command(run) };
    let said = format!("no-such-program-for-the-gate did not start: {why}");
    assert_eq!(passed(&step, folder.path()), fail(&[said.as_str()]));
    Ok(())
}

#[test]
fn a_coverage_step_that_fails_goes_on_to_name_what_no_test_runs() -> Tested {
    let folder = tempdir()?;
    let measured = Run {
        program: "cargo",
        arguments: &["llvm-cov", "nextest", "--no-such-option-of-the-tool"],
        environment: NO_ENVIRONMENT,
        packages: &[],
    };
    let step = Step { name: "tests", check: Check::Tests(measured) };
    let said = "the coverage report could not be read: EOF while parsing a value at line 1 column 0";
    assert_eq!(passed(&step, folder.path()), fail(&[said]));
    Ok(())
}

#[test]
fn a_test_step_fails_when_a_test_used_the_home_of_the_environment() -> Tested {
    let folder = tempdir()?;
    let made = Run {
        program: "cargo",
        arguments: &["new", "--lib", "--vcs", "none", "--quiet", GUARD_HOME],
        environment: NO_ENVIRONMENT,
        packages: &[],
    };
    let step = Step { name: "tests", check: Check::Tests(made) };
    let said = "a test used the home of the environment: give each test a temporary home of its own";
    assert_eq!(passed(&step, folder.path()), fail(&[said]));
    assert!(folder.path().join(GUARD_HOME).is_dir());
    Ok(())
}

#[test]
fn a_test_step_passes_when_the_guard_home_stays_untouched_and_clears_a_stale_one_first() -> Tested {
    let folder = tempdir()?;
    put(folder.path(), "target/guard-home/stale", "left by a run before")?;
    let step = Step { name: "tests", check: Check::Tests(cargo(&["--version"], NO_ENVIRONMENT)) };
    assert_eq!(passed(&step, folder.path()), pass(&[]));
    assert!(!folder.path().join(GUARD_HOME).exists());
    let failing =
        Step { name: "tests", check: Check::Tests(cargo(&["no-such-subcommand-for-the-gate"], NO_ENVIRONMENT)) };
    assert_eq!(passed(&failing, folder.path()), fail(&[]));
    Ok(())
}

#[test]
fn a_guard_home_that_cannot_be_cleared_fails_the_step_before_it_runs() -> Tested {
    let folder = tempdir()?;
    put(folder.path(), "target/guard-home", "a file where the folder should be")?;
    let why = failure(fs::remove_dir_all(folder.path().join(GUARD_HOME)));
    let step = Step { name: "tests", check: Check::Tests(cargo(&["--version"], NO_ENVIRONMENT)) };
    let said = format!("target/guard-home could not be cleared: {why}");
    assert_eq!(passed(&step, folder.path()), fail(&[said.as_str()]));
    Ok(())
}

#[test]
fn the_sealed_step_names_what_differs_from_the_seal() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    put(folder.path(), "AGENTS.md", "a")?;
    let step = Step { name: "sealed", check: Check::Told(Told::Sealed) };
    assert!(!passed(&step, folder.path()).green);
    seal::seal(folder.path())?;
    assert_eq!(passed(&step, folder.path()), pass(&[]));
    Ok(())
}

#[test]
fn the_structure_step_tells_each_fault_and_fails_while_there_is_one() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    put(folder.path(), "crates/one/src/lib.rs", "pub mod spare;\n")?;
    put(folder.path(), "crates/one/src/spare.rs", "pub fn idle() {}\n")?;
    put(folder.path(), "xtask/src/lib.rs", "")?;
    let step = Step { name: "structure", check: Check::Told(Told::Structure) };
    let result = passed(&step, folder.path());
    assert!(!result.green);
    assert_eq!(
        result.said.last().map(String::as_str),
        Some("crates/one has no recorded public interface: the reviewer records it with `cargo xtask api`")
    );
    assert_eq!(
        result.said.get(1).map(String::as_str),
        Some("crates/one/src/spare.rs:1: idle is public and unused: remove it or use it")
    );
    Ok(())
}

#[test]
fn the_mutants_and_attack_steps_need_a_ledger_and_a_debt_run_whose_tool_breaks_fails() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "crates/one/src/lib.rs", "fn alpha() {}")?;
    put(root, "xtask/src/lib.rs", "")?;
    let mutants = Step { name: "mutants", check: Check::Mutants(&[]) };
    let attack = Step { name: "attack", check: Check::Attack(&[]) };
    let unadopted = "crates/one has no ledger yet: the reviewer adopts it with `cargo xtask adopt PACKAGE`";
    assert_eq!(passed(&mutants, root), fail(&[unadopted]));
    assert_eq!(passed(&attack, root), fail(&[unadopted]));
    assert!(
        heard(|say| xtask::commands::run(
            &["adopt".to_owned(), "crates/one".to_owned()],
            root,
            &Gate { full: &[], bar: &[], alone: &[], clock: &crate::Ticking::started() },
            say
        ))
        .green
    );
    let broken = ["1 inherited functions are mutated to burn down the debt", "cargo mutants ended with code 1"];
    assert_eq!(passed(&mutants, root), fail(&broken));
    assert_eq!(passed(&attack, root), pass(&[]));
    Ok(())
}

#[test]
fn the_gate_defines_its_steps_in_order_and_the_bar_is_the_cheap_ones_with_the_ratchet() {
    let names: Vec<&str> = STEPS.iter().map(|step| step.name).collect();
    assert_eq!(
        names,
        [
            "format",
            "sealed",
            "tools",
            "lint",
            "structure",
            "advisories",
            "dependencies",
            "vet",
            "unused",
            "secrets",
            "history",
            "private",
            "tests",
            "linux",
            "mutants",
            "attack",
            "package",
            "packaged"
        ]
    );
    let bar: Vec<&str> = BAR.iter().map(|step| step.name).collect();
    assert_eq!(
        bar,
        [
            "format",
            "sealed",
            "tools",
            "ratchet",
            "ratchet-lint",
            "ratchet-programs",
            "ratchet-tests",
            "dependencies",
            "vet",
            "unused",
            "secrets",
            "history",
            "private",
            "staged",
            "staged-secrets"
        ]
    );
    assert_eq!(GATE.full.len(), STEPS.len());
    assert_eq!(GATE.bar.len(), BAR.len());
    assert_eq!(GUARD_HOME, "target/guard-home");
}

#[test]
fn the_steps_of_tools_private_words_and_the_ratchet_report_through_the_gate() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let tools = Step { name: "tools", check: Check::Told(Told::Tools) };
    assert_eq!(passed(&tools, root), pass(&[]));
    let private = Step { name: "private", check: Check::Told(Told::Private) };
    let unversioned = xtask::private::faults(root);
    assert!(unversioned.first().is_some_and(|fault| fault.starts_with(xtask::private::UNVERSIONED)));
    let shown: Vec<&str> = unversioned.iter().map(String::as_str).collect();
    assert_eq!(passed(&private, root), fail(&shown));
    let ratchet = Step { name: "ratchet", check: Check::Told(Told::Ratchet) };
    let unread =
        format!("the sources under {} cannot be read: {}", root.display(), failure(xtask::sources::read(root)));
    assert_eq!(passed(&ratchet, root), fail(&[unread.as_str()]));
    Ok(())
}

#[test]
fn the_linux_step_runs_in_wsl_from_a_windows_drive_and_passes_on_a_linux_host() -> Tested {
    use xtask::linux::{Linux, NATIVE, UNMOUNTED, mounted, on_linux};
    assert_eq!(mounted(std::path::Path::new("D:\\work\\sift")), Some("/mnt/d/work/sift".to_owned()));
    assert_eq!(mounted(std::path::Path::new("relative/folder")), None);
    assert_eq!(mounted(std::path::Path::new("AB:/work")), None);
    let folder = tempdir()?;
    let here =
        |host, program| heard(|say| on_linux(&Linux { root: folder.path(), host, program, libraries: &[] }, say));
    assert_eq!(here("linux", "wsl"), pass(&[NATIVE]));
    let relative = |say: &mut dyn FnMut(&str)| {
        on_linux(
            &Linux { root: std::path::Path::new("relative"), host: "windows", program: "wsl", libraries: &[] },
            say,
        )
    };
    assert_eq!(heard(relative), fail(&[UNMOUNTED]));
    let step = Step { name: "linux", check: Check::Linux("no-such-program-for-the-gate") };
    let through = passed(&step, folder.path());
    let expected_green = std::env::consts::OS == "linux";
    assert_eq!(through.green, expected_green);
    let absent = here("windows", "no-such-program-for-the-gate");
    assert!(!absent.green);
    assert!(absent.said.first().is_some_and(|said| said.starts_with("no-such-program-for-the-gate did not start: ")));
    Ok(())
}

#[test]
fn the_linux_step_checks_each_linux_tool_at_its_pinned_version() {
    let checks = xtask::linux::pinned();
    for version in ["cargo-nextest 0.9.152", "cargo-llvm-cov 0.9.2", "cargo-mutants 27.1.0"] {
        assert!(checks.contains(&format!("grep -qwF '{version}'")), "{checks}");
    }
    assert!(!checks.contains("cargo-deny"));
}

#[test]
fn the_linux_step_hands_the_runtime_of_wsl_to_its_tests_and_names_none_without_one() {
    use xtask::linux::{Exported, settled};
    let plain = "export PATH=\"$HOME/.cargo/bin:$PATH\" CARGO_TARGET_DIR=\"$HOME/.cache/sift4-target\" CLIPPY_CONF_DIR='/mnt/q/work' CARGO_ENCODED_RUSTFLAGS= RUSTC_WRAPPER= RUSTC_WORKSPACE_WRAPPER= LLVM_PROFILE_FILE_NAME='sift-%m-%p.profraw'";
    assert_eq!(settled("/mnt/q/work", &[]), plain);
    let runtime = Exported { variable: "ORT_DYLIB_PATH", path: "/mnt/q/runtime/libexample.so".to_owned() };
    let named = format!("{plain} ORT_DYLIB_PATH='/mnt/q/runtime/libexample.so'");
    assert_eq!(settled("/mnt/q/work", std::slice::from_ref(&runtime)), named);
    let pdf = Exported { variable: "PDFIUM_DYLIB_PATH", path: "/mnt/q/pdf/libexample.so".to_owned() };
    let both = format!("{named} PDFIUM_DYLIB_PATH='/mnt/q/pdf/libexample.so'");
    assert_eq!(settled("/mnt/q/work", &[runtime, pdf]), both);
}

#[test]
fn every_command_runs_without_inherited_rustflags_or_wrappers_and_with_the_gates_own_clippy_settings() {
    let run = xtask::processes::Run {
        program: "cargo",
        arguments: &["clippy"],
        environment: &[xtask::processes::EnvPair { name: "SIFT_EXTRA", value: "kept" }],
        packages: &[],
    };
    let root = std::path::Path::new("/fictional/root");
    let built = xtask::processes::command(&run, root);
    let mut set: Vec<String> = built
        .get_envs()
        .filter_map(|(name, value)| Some(format!("{}={}", name.to_string_lossy(), value?.to_string_lossy())))
        .collect();
    set.sort();
    assert_eq!(
        set,
        [
            "CARGO_ENCODED_RUSTFLAGS=".to_owned(),
            format!("CLIPPY_CONF_DIR={}", root.display()),
            "LLVM_PROFILE_FILE_NAME=sift-%m-%p.profraw".to_owned(),
            "RUSTC_WORKSPACE_WRAPPER=".to_owned(),
            "RUSTC_WRAPPER=".to_owned(),
            "SIFT_EXTRA=kept".to_owned(),
        ]
    );
}

fn unset(program: &'static str) -> Vec<String> {
    let run = xtask::processes::Run::plain(program, &[]);
    let built = xtask::processes::command(&run, std::path::Path::new("/fictional/root"));
    let gone = built.get_envs().filter(|(_, value)| value.is_none());
    let mut names: Vec<String> = gone.map(|(name, _)| name.to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

#[test]
fn what_cargo_starts_does_not_learn_which_repository_the_commit_that_runs_the_gate_is_in() {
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
    assert_eq!(unset("cargo"), naming);
    assert_eq!(unset("gitleaks"), ["SIFT_GATE_TURN"]);
}

#[test]
fn the_ratchet_lints_and_tests_its_own_packages_named_as_cargo_names_them() {
    let ratcheted: Vec<&[&str]> = BAR
        .iter()
        .filter_map(|step| match &step.check {
            Check::Command(run) | Check::Tests(run) => Some(run.packages),
            Check::Dependencies(_)
            | Check::Advisories(_)
            | Check::Told(_)
            | Check::Linux(_)
            | Check::Mutants(_)
            | Check::Attack(_)
            | Check::Package(_) => None,
        })
        .filter(|packages| !packages.is_empty())
        .collect();
    assert_eq!(ratcheted, [xtask::ratchet::RATCHET, xtask::ratchet::RATCHET]);
    let run = Run {
        program: "cargo",
        arguments: &["clippy", "--locked"],
        environment: &[],
        packages: &["xtask", "crates/core"],
    };
    let built = xtask::processes::command(&run, std::path::Path::new("/fictional/root"));
    let arguments: Vec<String> = built.get_args().map(|argument| argument.to_string_lossy().into_owned()).collect();
    assert_eq!(arguments, ["clippy", "--locked", "--package", "xtask", "--package", "sift-core"]);
}

#[test]
fn the_ratchet_lints_its_packages_alone_and_not_the_workspace_crates_they_build_on() {
    let linted = BAR.iter().find(|step| step.name == "ratchet-lint").map(|step| match &step.check {
        Check::Command(run) => run.arguments,
        Check::Tests(_)
        | Check::Dependencies(_)
        | Check::Advisories(_)
        | Check::Told(_)
        | Check::Linux(_)
        | Check::Mutants(_)
        | Check::Attack(_)
        | Check::Package(_) => &[],
    });
    assert_eq!(linted, Some(["clippy", "--locked", "--all-targets", "--no-deps"].as_slice()));
}

#[test]
fn a_plain_run_sets_no_variable_and_covers_the_whole_workspace() {
    let run = Run::plain("cargo-machete", &["--skip-target-dir"]);
    let built = xtask::processes::command(&run, std::path::Path::new("/fictional/root"));
    let arguments: Vec<String> = built.get_args().map(|argument| argument.to_string_lossy().into_owned()).collect();
    assert_eq!(built.get_program(), "cargo-machete");
    assert_eq!(arguments, ["--skip-target-dir"]);
    assert!(run.environment.is_empty() && run.packages.is_empty());
}
