use std::path::{Path, PathBuf};

use crate::advisories::{self, Copy};
use crate::linux::{Exported, Linux, handed, on_linux};
use crate::package::{Parcel, Site, packed};
use crate::processes::{COVERAGE_REPORT, EnvPair, Run, WHOLE_TESTS, command, guarded, ran, told};
use crate::proof::Tool;
use crate::turns::{self, Clock, Wall};
use crate::unrun::{MEASURED, explain};
use crate::{
    coverage, excused, features, layout, linux, private, proof, ratchet, seal, staged, structure, times, tools,
};

#[derive(Clone, Copy)]
pub enum Told {
    Structure,
    Sealed,
    Tools,
    Private,
    Staged,
    Ratchet,
    Layout,
    StagedLayout,
    Features,
}

impl Told {
    #[must_use]
    pub fn faults(self, root: &Path) -> Vec<String> {
        match self {
            Self::Structure => structure::faults(root),
            Self::Sealed => seal::faults(root),
            Self::Tools => {
                let mut found = tools::faults(tools::PINNED);
                for paired in tools::LIBRARIES {
                    let here = std::env::var_os(paired.here.variable).map(PathBuf::from);
                    let linux = std::env::var(paired.linux.variable).ok();
                    let host = std::env::consts::OS;
                    found.extend(tools::paired_faults(paired, host, here.as_deref(), linux.as_deref()));
                }
                found
            }
            Self::Private => private::faults(root),
            Self::Staged => staged::faults(root),
            Self::Ratchet => ratchet::faults(root, ratchet::RATCHET),
            Self::Layout => layout::faults(root),
            Self::StagedLayout => layout::staged_faults(root),
            Self::Features => features::faults(root, PARCEL.crates),
        }
    }
}

pub enum Check {
    Command(Run),
    Dependencies(Run),
    Advisories(Run),
    Tests(Run),
    Told(Told),
    Linux(&'static str),
    Mutants(&'static [&'static str]),
    Attack(&'static [&'static str]),
    Package(Parcel),
}

pub struct Step {
    pub name: &'static str,
    pub check: Check,
}

fn covered(run: &Run, root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    let measured = run.arguments.first() == MEASURED.first();
    if let Err(error) = times::clear(root) {
        say(&format!("{}: {error}", times::UNCLEARED));
        return false;
    }
    let folder = coverage::folder(root, run.build_folder().as_deref());
    let passed = guarded(&mut command(run, root), root, say);
    let whole = passed && (!measured || coverage::covered(root, &folder, run.packages, say));
    if !whole && measured {
        explain(&Run { arguments: MEASURED, ..*run }, root, say);
    }
    let timely = !passed || !measured || times::timely(root, say);
    whole && timely
}

fn advised(run: &Run, root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    let copies = advisories::copies(std::env::var_os("CARGO_HOME"), std::env::home_dir());
    let copy = Copy { copies: &copies, now: Wall.now() };
    advisories::checked(&copy, &mut command(run, root), root, say)
}

#[must_use]
pub fn exported(root: &Path) -> Vec<Exported> {
    let above = turns::held(root).as_ref().and_then(handed);
    linux::libraries(&|variable| std::env::var(variable).ok()).into_iter().chain(above).collect()
}

pub struct Gate<'a> {
    pub full: &'a [Step],
    pub bar: &'a [Step],
    pub alone: &'a [&'a str],
    pub clock: &'a dyn Clock,
}

impl Step {
    pub fn passed(&self, root: &Path, say: &mut dyn FnMut(&str)) -> bool {
        match &self.check {
            Check::Command(run) => ran(&mut command(run, root), root, say),
            Check::Dependencies(run) => advised(run, root, say),
            Check::Advisories(run) => advisories::fetched_anew(&mut command(run, root), root, say),
            Check::Tests(run) => covered(run, root, say),
            Check::Told(check) => told(&check.faults(root), say),
            Check::Linux(program) => {
                let linux = Linux { root, host: std::env::consts::OS, program, libraries: &exported(root) };
                on_linux(&linux, say)
            }
            Check::Mutants(packages) => {
                let tool = Tool { root, mutate: &proof::cargo_mutants, excused: excused::EXCUSED };
                proof::mutants(&tool, packages, say)
            }
            Check::Attack(packages) => proof::attack(root, packages, say),
            Check::Package(parcel) => {
                let library = std::env::var_os(tools::PDF.variable).map(PathBuf::from);
                packed(parcel, &Site { root, library: library.as_deref() }, say)
            }
        }
    }
}

const PLAIN: &[EnvPair] = &[];
const RATCHET_PROGRAMS: &[&str] =
    &["build", "--locked", "--package", "sift-infer", "--bin", "sift-model", "--target-dir", "target/llvm-cov-target"];
const TESTS: &[&str] =
    &["llvm-cov", "nextest", "--locked", "--failure-mode", "all", "--summary-only", "--output-path", COVERAGE_REPORT];
const PACKAGE_FOLDER: &str = if cfg!(windows) { "target/package" } else { "target/package-unix" };
const PACKAGED_PROGRAM: &str = if cfg!(windows) { "target/package/bin/sift" } else { "target/package-unix/bin/sift" };
const INSTALL_COMMAND: &[&str] =
    &["install", "--path", "crates/cli", "--locked", "--root", PACKAGE_FOLDER, "--force", "--quiet"];
const INSTALL_MODEL: &[&str] =
    &["install", "--path", "crates/infer", "--locked", "--root", PACKAGE_FOLDER, "--force", "--quiet"];
const INSTALL_CONVERT: &[&str] =
    &["install", "--path", "crates/convert", "--locked", "--root", PACKAGE_FOLDER, "--force", "--quiet"];
pub const PARCEL: Parcel = Parcel {
    installs: &[
        Run::plain("cargo", INSTALL_COMMAND),
        Run::plain("cargo", INSTALL_MODEL),
        Run::plain("cargo", INSTALL_CONVERT),
    ],
    survey: Run::plain("cargo", &["metadata", "--format-version", "1", "--locked"]),
    folder: PACKAGE_FOLDER,
    programs: &["sift", "sift-model", "sift-convert"],
    crates: &["sift-cli", "sift-infer", "sift-convert"],
    compiler: "rustc",
};
const PACKAGED: &[&str] = &["nextest", "run", "--package", "sift-cli", "--locked", "smoke"];

const FORMAT_STEP: Step =
    Step { name: "format", check: Check::Command(Run::plain("cargo", &["fmt", "--all", "--check"])) };
const SEALED_STEP: Step = Step { name: "sealed", check: Check::Told(Told::Sealed) };
const TOOLS_STEP: Step = Step { name: "tools", check: Check::Told(Told::Tools) };
const ADVISORIES_STEP: Step =
    Step { name: "advisories", check: Check::Advisories(Run::plain("cargo", &["deny", "fetch", "db", "index"])) };
const DEPENDENCIES_STEP: Step =
    Step { name: "dependencies", check: Check::Dependencies(Run::plain("cargo", &["deny", "--offline", "check"])) };
const FEATURES_STEP: Step = Step { name: "features", check: Check::Told(Told::Features) };
const VET_STEP: Step = Step { name: "vet", check: Check::Command(Run::plain("cargo", &["vet", "--locked"])) };
const UNUSED_STEP: Step =
    Step { name: "unused", check: Check::Command(Run::plain("cargo-machete", &["--skip-target-dir"])) };
const SECRETS_STEP: Step =
    Step { name: "secrets", check: Check::Command(Run::plain("gitleaks", &["dir", ".", "--no-banner", "--redact"])) };
const HISTORY_STEP: Step =
    Step { name: "history", check: Check::Command(Run::plain("gitleaks", &["git", ".", "--no-banner", "--redact"])) };
const PRIVATE_STEP: Step = Step { name: "private", check: Check::Told(Told::Private) };
const STAGED_STEP: Step = Step { name: "staged", check: Check::Told(Told::Staged) };
const STAGED_SECRETS_STEP: Step = Step {
    name: "staged-secrets",
    check: Check::Command(Run::plain("gitleaks", &["git", ".", "--pre-commit", "--staged", "--no-banner", "--redact"])),
};

pub const STEPS: &[Step] = &[
    FORMAT_STEP,
    SEALED_STEP,
    TOOLS_STEP,
    Step {
        name: "lint",
        check: Check::Command(Run::plain("cargo", &["clippy", "--workspace", "--all-targets", "--locked"])),
    },
    Step { name: "structure", check: Check::Told(Told::Structure) },
    Step { name: "layout", check: Check::Told(Told::Layout) },
    ADVISORIES_STEP,
    DEPENDENCIES_STEP,
    FEATURES_STEP,
    VET_STEP,
    UNUSED_STEP,
    SECRETS_STEP,
    HISTORY_STEP,
    PRIVATE_STEP,
    Step { name: "tests", check: Check::Tests(Run::plain("cargo", WHOLE_TESTS)) },
    Step { name: "linux", check: Check::Linux("wsl") },
    Step { name: "mutants", check: Check::Mutants(&[]) },
    Step { name: "attack", check: Check::Attack(&[]) },
    Step { name: "package", check: Check::Package(PARCEL) },
    Step {
        name: "packaged",
        check: Check::Command(Run {
            program: "cargo",
            arguments: PACKAGED,
            environment: &[EnvPair { name: "SIFT_PACKAGED", value: PACKAGED_PROGRAM }],
            packages: &[],
        }),
    },
];

pub const BAR: &[Step] = &[
    FORMAT_STEP,
    SEALED_STEP,
    TOOLS_STEP,
    Step { name: "ratchet", check: Check::Told(Told::Ratchet) },
    Step {
        name: "ratchet-lint",
        check: Check::Command(Run {
            program: "cargo",
            arguments: &["clippy", "--locked", "--all-targets", "--no-deps"],
            environment: PLAIN,
            packages: ratchet::RATCHET,
        }),
    },
    Step { name: "ratchet-programs", check: Check::Command(Run::plain("cargo", RATCHET_PROGRAMS)) },
    Step {
        name: "ratchet-tests",
        check: Check::Tests(Run { program: "cargo", arguments: TESTS, environment: PLAIN, packages: ratchet::RATCHET }),
    },
    DEPENDENCIES_STEP,
    FEATURES_STEP,
    VET_STEP,
    UNUSED_STEP,
    SECRETS_STEP,
    HISTORY_STEP,
    PRIVATE_STEP,
    STAGED_STEP,
    Step { name: "staged-layout", check: Check::Told(Told::StagedLayout) },
    STAGED_SECRETS_STEP,
];

pub const ALONE: &[&str] =
    &["lint", "tests", "linux", "mutants", "package", "packaged", "ratchet-lint", "ratchet-programs", "ratchet-tests"];

pub const GATE: Gate<'static> = Gate { full: STEPS, bar: BAR, alone: ALONE, clock: &Wall };
