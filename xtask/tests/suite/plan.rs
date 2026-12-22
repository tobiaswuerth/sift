use tempfile::tempdir;
use xtask::steps::{BAR, Check, GATE, STEPS, Step};

use crate::steps::{NO_ENVIRONMENT, cargo, passed};
use crate::{Tested, fail, pass};

fn named(steps: &[Step], wanted: fn(&Check) -> bool) -> Vec<&'static str> {
    steps.iter().filter(|step| wanted(&step.check)).map(|step| step.name).collect()
}

#[test]
fn every_step_that_builds_or_runs_tests_is_one_that_runs_alone() {
    let alone = [
        "lint",
        "tests",
        "linux",
        "mutants",
        "package",
        "packaged",
        "ratchet-lint",
        "ratchet-programs",
        "ratchet-tests",
    ];
    assert_eq!(xtask::steps::ALONE, alone);
    assert_eq!(GATE.alone, alone);
    let all: Vec<&str> = STEPS.iter().chain(BAR).map(|step| step.name).collect();
    let unknown: Vec<&&str> = alone.iter().filter(|name| !all.contains(name)).collect();
    assert_eq!(unknown, Vec::<&&str>::new());
    let heavy =
        |check: &Check| matches!(check, Check::Tests(_) | Check::Linux(_) | Check::Mutants(_) | Check::Package(_));
    assert_eq!(named(STEPS, heavy), ["tests", "linux", "mutants", "package"]);
    assert_eq!(named(BAR, heavy), ["ratchet-tests"]);
    let builds = |check: &Check| {
        let building = ["clippy", "build", "nextest", "install", "llvm-cov"];
        matches!(check, Check::Command(run) if run.arguments.first().is_some_and(|first| building.contains(first)))
    };
    assert_eq!(named(STEPS, builds), ["lint", "packaged"]);
    assert_eq!(named(BAR, builds), ["ratchet-lint", "ratchet-programs"]);
}

#[test]
fn the_dependencies_are_checked_without_a_network_and_the_fetch_is_a_step_of_the_full_gate_alone() {
    let commands = |steps: &'static [Step]| -> Vec<String> {
        let told = steps.iter().filter_map(|step| match &step.check {
            Check::Dependencies(run) => {
                Some(format!("{} checks with {} {}", step.name, run.program, run.arguments.join(" ")))
            }
            Check::Advisories(run) => {
                Some(format!("{} fetches with {} {}", step.name, run.program, run.arguments.join(" ")))
            }
            Check::Command(_)
            | Check::Tests(_)
            | Check::Told(_)
            | Check::Linux(_)
            | Check::Mutants(_)
            | Check::Attack(_)
            | Check::Package(_) => None,
        });
        told.collect()
    };
    let checked = "dependencies checks with cargo deny --offline check";
    assert_eq!(commands(STEPS), ["advisories fetches with cargo deny fetch db index", checked]);
    assert_eq!(commands(BAR), [checked]);
}

#[test]
fn the_steps_of_the_advisories_reach_their_checks_through_the_gate() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let unknown = cargo(&["no-such-subcommand-for-the-gate"], NO_ENVIRONMENT);
    let checked = Step { name: "dependencies", check: Check::Dependencies(unknown) };
    assert!(!passed(&checked, root).green);
    let fetched = Step { name: "advisories", check: Check::Advisories(cargo(&["--version"], NO_ENVIRONMENT)) };
    assert_eq!(passed(&fetched, root), pass(&[]));
    let unfetched = Step {
        name: "advisories",
        check: Check::Advisories(cargo(&["no-such-subcommand-for-the-gate"], NO_ENVIRONMENT)),
    };
    assert_eq!(passed(&unfetched, root), fail(&[xtask::advisories::UNFETCHED]));
    Ok(())
}

#[test]
fn the_linux_step_exports_the_turn_only_while_this_run_holds_it_and_names_itself_as_the_holder() -> Tested {
    use xtask::turns::{self, Asked, Clock};
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    let turn = || -> Vec<String> {
        let all = xtask::steps::exported(root).into_iter();
        all.filter(|exported| exported.variable == "SIFT_GATE_TURN").map(|exported| exported.path).collect()
    };
    assert_eq!(turn(), Vec::<String>::new());
    let clock = crate::Ticking::started();
    let asked = Asked { root, run: "gate linux", clock: &clock, above: None };
    let mut inside = Vec::new();
    assert!(turns::alone(&asked, &mut |_| {}, |_| {
        inside = turn();
        true
    }));
    let record = xtask::linux::mounted(&turns::record(root)?);
    let own = record.map(|record| format!("{} {} {record}", std::process::id(), clock.now().as_secs()));
    assert_eq!(inside, own.into_iter().collect::<Vec<String>>());
    assert_eq!(inside.len(), usize::from(std::env::consts::OS == "windows"));
    assert_eq!(turn(), Vec::<String>::new());
    std::fs::write(turns::record(root)?, "bar\n/fictional/checkout\n1\n7\n")?;
    assert_eq!(turn(), Vec::<String>::new());
    Ok(())
}

#[test]
fn the_linux_step_hands_the_turn_it_runs_under_to_the_gate_inside() {
    use std::time::Duration;
    use xtask::linux::{handed, settled};
    use xtask::turns::Above;
    let above = |record: &str| Above { process: 7, since: Duration::from_secs(9), record: record.into() };
    let shown =
        |record: &str| handed(&above(record)).map(|exported| format!("{}={}", exported.variable, exported.path));
    let seen = shown("D:\\work\\.git\\sift-turn\\holder");
    assert_eq!(seen.as_deref(), Some("SIFT_GATE_TURN=7 9 /mnt/d/work/.git/sift-turn/holder"));
    assert_eq!(shown("relative/holder"), None);
    let exported: Vec<_> = handed(&above("D:/work/.git/sift-turn/holder")).into_iter().collect();
    assert!(settled("/mnt/d/work", &exported).ends_with(" SIFT_GATE_TURN='7 9 /mnt/d/work/.git/sift-turn/holder'"));
}

#[test]
fn a_plain_run_sets_no_variable_and_covers_the_whole_workspace() {
    let run = xtask::processes::Run::plain("cargo-machete", &["--skip-target-dir"]);
    let built = xtask::processes::command(&run, std::path::Path::new("/fictional/root"));
    let arguments: Vec<String> = built.get_args().map(|argument| argument.to_string_lossy().into_owned()).collect();
    assert_eq!(built.get_program(), "cargo-machete");
    assert_eq!(arguments, ["--skip-target-dir"]);
    assert!(run.environment.is_empty() && run.packages.is_empty());
}
