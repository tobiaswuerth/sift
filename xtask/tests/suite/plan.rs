use tempfile::tempdir;
use xtask::packaged::Packing;
use xtask::processes::Run;
use xtask::ratchet::RATCHET;
use xtask::steps::{BAR, Check, STEPS, Step};

use crate::Tested;

fn named(steps: &[Step], wanted: fn(&Check) -> bool) -> Vec<&'static str> {
    steps.iter().filter(|step| wanted(&step.check)).map(|step| step.name).collect()
}

const LIGHT: &[&str] = &[
    "cargo fmt",
    "cargo deny",
    "cargo update",
    "cargo vet",
    "cargo-machete --skip-target-dir",
    "gitleaks dir",
    "gitleaks git",
];

fn told(run: &Run) -> String {
    let set: Vec<String> = run.environment.iter().map(|pair| format!("{}={} ", pair.name, pair.value)).collect();
    let scope = match run.packages {
        [] => String::new(),
        packages if packages == RATCHET => " for the ratchet".to_owned(),
        packages => format!(" for {packages:?}"),
    };
    format!("{}{} {}{scope}", set.concat(), run.program, run.arguments.join(" "))
}

fn described(step: &Step) -> String {
    let does = match &step.check {
        Check::Command(run) => format!("runs {}", told(run)),
        Check::Unused(run) => format!("runs and hears {}", told(run)),
        Check::Build(run) => format!("builds with {}", told(run)),
        Check::Dependencies(run) => format!("asks the age of the advisories and runs {}", told(run)),
        Check::Vetted(run) => format!("copies the audits and runs {}", told(run)),
        Check::Advisories(runs) => {
            format!("fetches with {}", runs.iter().map(told).collect::<Vec<String>>().join(" and "))
        }
        Check::Tests(run) => format!("measures {}", told(run)),
        Check::Told(check) => format!("asks {check:?}"),
        Check::Linux(program) => format!("goes through {program}"),
        Check::Mutants(packages) => format!("mutates {packages:?}"),
        Check::Attack(packages) => format!("asks for the attack on {packages:?}"),
        Check::Package(Packing::Made(parcel)) => format!("packs {:?} into {}", parcel.programs, parcel.folder),
        Check::Package(Packing::Tried(trial)) => {
            format!("tries {} with {}", trial.parcel.folder, told(&trial.tests))
        }
    };
    format!("{} {does}", step.name)
}

const SHARED: [&str; 9] = [
    "format runs cargo fmt --all --check",
    "sealed asks Sealed",
    "tools asks Tools",
    "dependencies asks the age of the advisories and runs cargo deny --locked --offline check -D warnings",
    "features asks Features",
    "vet copies the audits and runs cargo vet --locked --store-path target/vet-store",
    "unused runs and hears cargo-machete --skip-target-dir",
    "secrets runs gitleaks dir . --no-banner --redact --verbose --ignore-gitleaks-allow --max-archive-depth 2",
    "history runs gitleaks git . --no-banner --redact --verbose --ignore-gitleaks-allow --log-opts=--full-history --text --diff-merges=remerge HEAD",
];

fn whole(own: &[&'static str]) -> Vec<&'static str> {
    let mut lines = [&SHARED[..], &["private asks Private"], own].concat();
    lines.sort_unstable();
    lines
}

fn sorted(steps: &[Step]) -> Vec<String> {
    let mut lines: Vec<String> = steps.iter().map(described).collect();
    lines.sort();
    lines
}

#[test]
fn every_step_of_the_gate_runs_exactly_this_program_with_these_words_or_asks_this_check() {
    let own = [
        "lint builds with cargo clippy --workspace --all-targets --locked",
        "structure asks Structure",
        "layout asks Layout",
        "advisories fetches with cargo update --dry-run --quiet and cargo deny --locked fetch db",
        "tests measures cargo llvm-cov nextest --workspace --locked --failure-mode all --summary-only --output-path \
         target/llvm-cov-report.txt",
        "linux goes through wsl",
        "mutants mutates []",
        "attack asks for the attack on []",
    ];
    let parcel = if cfg!(windows) {
        [
            "package packs [\"sift\", \"sift-model\", \"sift-convert\"] into target/package",
            "packaged tries target/package with cargo nextest run --package sift-cli --locked --no-tests fail smoke",
        ]
    } else {
        [
            "package packs [\"sift\", \"sift-model\", \"sift-convert\"] into target/package-unix",
            "packaged tries target/package-unix with cargo nextest run --package sift-cli --locked --no-tests fail smoke",
        ]
    };
    assert_eq!(sorted(STEPS), whole(&[&own[..], &parcel[..]].concat()));
}

#[test]
fn every_step_of_the_bar_runs_exactly_this_program_with_these_words_or_asks_this_check() {
    let own = [
        "guard asks Guard",
        "ratchet asks Ratchet",
        "ratchet-lint builds with cargo clippy --locked --all-targets --no-deps for the ratchet",
        "ratchet-tests measures cargo llvm-cov nextest --locked --failure-mode all --summary-only --output-path \
         target/llvm-cov-report.txt for the ratchet",
        "staged asks Staged",
        "staged-layout asks StagedLayout",
        "staged-secrets runs gitleaks git . --pre-commit --staged --no-banner --redact --verbose --ignore-gitleaks-allow",
    ];
    assert_eq!(sorted(BAR), whole(&own));
}

#[test]
fn every_step_that_builds_or_runs_tests_is_one_that_runs_alone() {
    let alone = |steps: &[Step]| named(steps, Check::alone);
    assert_eq!(alone(STEPS), ["lint", "tests", "linux", "mutants", "package", "packaged"]);
    assert_eq!(alone(BAR), ["ratchet-lint", "ratchet-tests"]);
}

#[test]
fn a_step_that_takes_no_turn_starts_only_a_program_known_to_build_nothing() {
    let started = |check: &'static Check| match check {
        Check::Command(run) | Check::Unused(run) | Check::Vetted(run) | Check::Dependencies(run) => {
            std::slice::from_ref(run)
        }
        Check::Advisories(runs) => *runs,
        Check::Build(_)
        | Check::Tests(_)
        | Check::Told(_)
        | Check::Linux(_)
        | Check::Mutants(_)
        | Check::Attack(_)
        | Check::Package(_) => &[],
    };
    let steps = STEPS.iter().chain(BAR);
    let runs: Vec<&Run> = steps.flat_map(|step| started(&step.check)).collect();
    let shown = |run: &&Run| format!("{} {}", run.program, run.arguments.first().copied().unwrap_or_default());
    let heavy: Vec<String> = runs.iter().map(shown).filter(|shown| !LIGHT.contains(&shown.as_str())).collect();
    assert_eq!(heavy, Vec::<String>::new());
    assert_eq!(runs.len(), 15);
}

#[test]
fn the_dependencies_are_checked_without_a_network_and_the_fetch_is_a_step_of_the_full_gate_alone() {
    let commands = |steps: &'static [Step]| -> Vec<String> {
        let told = steps.iter().filter_map(|step| match &step.check {
            Check::Dependencies(run) => {
                Some(format!("{} checks with {} {}", step.name, run.program, run.arguments.join(" ")))
            }
            Check::Advisories(runs) => {
                let fetches: Vec<String> =
                    runs.iter().map(|run| format!("{} {}", run.program, run.arguments.join(" "))).collect();
                Some(format!("{} fetches with {}", step.name, fetches.join(" and ")))
            }
            Check::Command(_)
            | Check::Unused(_)
            | Check::Vetted(_)
            | Check::Build(_)
            | Check::Tests(_)
            | Check::Told(_)
            | Check::Linux(_)
            | Check::Mutants(_)
            | Check::Attack(_)
            | Check::Package(_) => None,
        });
        told.collect()
    };
    let checked = "dependencies checks with cargo deny --locked --offline check -D warnings";
    let fetched = "advisories fetches with cargo update --dry-run --quiet and cargo deny --locked fetch db";
    assert_eq!(commands(STEPS), [fetched, checked]);
    assert_eq!(commands(BAR), [checked]);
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
