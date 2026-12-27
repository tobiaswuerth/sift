use std::path::Path;
use std::process::Command;
use std::time::Duration;

use crate::advisories;
use crate::linux::{Exported, Linux, handed, on_linux};
use crate::package::Parcel;
use crate::packaged::{Packing, Trial};
use crate::processes::{COVERAGE_REPORT, EnvPair, Run, WHOLE_TESTS, allowance, command, faultless, guarded, ran, told};
use crate::supply::{self, Chain};
use crate::tools::Kit;
use crate::tries::Tool;
use crate::turns::{self, Clock, Wall};
use crate::verdict::Measurement;
use crate::{
    commits, compilers, coverage, exemptions, features, layout, linux, notices, posted, proof, ratchet, seal, staged,
    structure, times, tools, verdict, vetting,
};

const MEASURING: &str = "llvm-cov";
const MEASURED_INTO: [&str; 2] = ["CARGO_LLVM_COV_TARGET_DIR", "CARGO_LLVM_COV_BUILD_DIR"];
const IN_THE_WAY: &str = "what an earlier run measured lies in the way: end the program that holds it";
pub const UNJUDGED: &str = "no line is judged: the run of the tests did not pass, and what it left out is no gap";

#[derive(Clone, Copy, Debug)]
pub enum Told {
    Structure,
    Sealed,
    Guard,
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
            Self::Structure => structure::faults(root, &structure::ALLOWLISTS),
            Self::Sealed => seal::faults(root),
            Self::Guard => posted::faults(root),
            Self::Tools => tools::kit_faults(&Kit {
                root,
                home: std::env::home_dir(),
                pinned: tools::PINNED,
                libraries: tools::LIBRARIES,
                host: std::env::consts::OS,
                named: &|variable| std::env::var_os(variable),
            }),
            Self::Private => commits::all_faults(root),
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
    Unused(Run),
    Build(Run),
    Dependencies(Run),
    Vetted(Run),
    Advisories(&'static [Run]),
    Tests(Run),
    Told(Told),
    Linux(&'static str),
    Mutants(&'static [&'static str]),
    Attack(&'static [&'static str]),
    Package(Packing),
}

impl Check {
    #[must_use]
    pub const fn alone(&self) -> bool {
        match self {
            Self::Build(_) | Self::Tests(_) | Self::Linux(_) | Self::Mutants(_) | Self::Package(_) => true,
            Self::Command(_)
            | Self::Unused(_)
            | Self::Vetted(_)
            | Self::Dependencies(_)
            | Self::Advisories(_)
            | Self::Told(_)
            | Self::Attack(_) => false,
        }
    }
}

pub struct Step {
    pub name: &'static str,
    pub check: Check,
}

fn covered(run: &Run, root: &Path, limit: Duration, say: &mut dyn FnMut(&str)) -> bool {
    if let Err(error) = times::clear(root) {
        say(&format!("{}: {error}", times::UNCLEARED));
        return false;
    }
    if run.arguments.first() != Some(&MEASURING) {
        return guarded(&mut command(run, root), root, limit, say);
    }
    let folder = coverage::folder(root, run.build_folder().as_deref());
    if let Err(error) = coverage::clear(&folder) {
        say(&format!("{IN_THE_WAY}: {error}"));
        return false;
    }
    if !guarded(command(run, root).envs(MEASURED_INTO.map(|name| (name, &folder))), root, limit, say) {
        say(UNJUDGED);
        return false;
    }
    let tests = match times::tests(root) {
        Ok(tests) => tests,
        Err(error) => {
            say(&error.to_string());
            return false;
        }
    };
    let timely = times::timely(root, say);
    verdict::covered(&Measurement { root, folder: &folder, packages: run.packages, tests: &tests }, say) && timely
}

fn advised(run: &Run, root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    advisories::checked(&mut command(run, root), root, Wall.now(), say)
}

fn fetched(runs: &[Run], root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    let mut fetches: Vec<Command> = runs.iter().map(|run| command(run, root)).collect();
    advisories::fetched_anew(&mut fetches, root, Wall.now(), say)
}

#[must_use]
pub fn exported(root: &Path) -> Vec<Exported> {
    let above = turns::held(root).as_ref().and_then(handed);
    linux::libraries(&|variable| std::env::var(variable).ok()).into_iter().chain(above).collect()
}

pub struct Gate<'a> {
    pub full: &'a [Step],
    pub bar: &'a [Step],
    pub clock: &'a dyn Clock,
}

impl Step {
    #[must_use]
    pub fn limit(&self) -> Duration {
        allowance(self.name)
    }

    #[must_use]
    pub fn looks_beyond_the_tree(&self) -> bool {
        BEYOND_THE_TREE.contains(&self.name)
    }

    fn started(&self, run: &Run, root: &Path, say: &mut dyn FnMut(&str)) -> bool {
        let mut command = command(run, root);
        if matches!(self.check, Check::Unused(_)) {
            return faultless(&mut command, root, self.limit(), say);
        }
        ran(&mut command, root, self.limit(), say)
    }

    pub fn passed(&self, root: &Path, say: &mut dyn FnMut(&str)) -> bool {
        match &self.check {
            Check::Command(run) | Check::Build(run) | Check::Unused(run) => self.started(run, root, say),
            Check::Dependencies(run) => advised(run, root, say),
            Check::Vetted(run) => {
                let chain =
                    Chain { root, recorded: exemptions::RECORDED, trusted: exemptions::TRUSTED, now: Wall.now() };
                supply::vetted(&mut command(run, root), &chain, self.limit(), say)
            }
            Check::Advisories(runs) => fetched(runs, root, say),
            Check::Tests(run) => covered(run, root, self.limit(), say),
            Check::Told(check) => told(&check.faults(root), say),
            Check::Linux(program) => {
                let linux = Linux { root, host: std::env::consts::OS, program, libraries: &exported(root) };
                on_linux(&linux, say)
            }
            Check::Mutants(packages) => proof::mutants(&Tool::installed(root), packages, say),
            Check::Attack(packages) => proof::attack(root, packages, say),
            Check::Package(packing) => packing.passed(root, self.limit(), say),
        }
    }
}

const PLAIN: &[EnvPair] = &[];
const TESTS: &[&str] =
    &["llvm-cov", "nextest", "--locked", "--failure-mode", "all", "--summary-only", "--output-path", COVERAGE_REPORT];
const PACKAGE_FOLDER: &str = if cfg!(windows) { "target/package" } else { "target/package-unix" };
const INSTALL_COMMAND: &[&str] =
    &["install", "--path", "crates/cli", "--locked", "--root", PACKAGE_FOLDER, "--no-track", "--quiet"];
const INSTALL_MODEL: &[&str] =
    &["install", "--path", "crates/infer", "--locked", "--root", PACKAGE_FOLDER, "--no-track", "--quiet"];
const INSTALL_CONVERT: &[&str] =
    &["install", "--path", "crates/convert", "--locked", "--root", PACKAGE_FOLDER, "--no-track", "--quiet"];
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
    licences: tools::PDF_LICENCES,
    latin: notices::LATIN,
    c_compiler: compilers::c_compiler,
};
const PACKAGED: &[&str] = &["nextest", "run", "--package", "sift-cli", "--locked", "--no-tests", "fail", "smoke"];

const FORMAT_STEP: Step =
    Step { name: "format", check: Check::Command(Run::plain("cargo", &["fmt", "--all", "--check"])) };
const SEALED_STEP: Step = Step { name: "sealed", check: Check::Told(Told::Sealed) };
const TOOLS_STEP: Step = Step { name: "tools", check: Check::Told(Told::Tools) };
const ASK_INDEX: Run = Run::plain("cargo", &["update", "--dry-run", "--quiet"]);
const FETCH_DATABASE: Run = Run::plain("cargo", &["deny", "--locked", "fetch", "db"]);
const ADVISORIES_STEP: Step = Step { name: "advisories", check: Check::Advisories(&[ASK_INDEX, FETCH_DATABASE]) };
const DENY: Run = Run::plain("cargo", &["deny", "--locked", "--offline", "check", "-D", "warnings"]);
const DEPENDENCIES_STEP: Step = Step { name: "dependencies", check: Check::Dependencies(DENY) };
const FEATURES_STEP: Step = Step { name: "features", check: Check::Told(Told::Features) };
const VET: &[&str] = &["vet", "--locked", "--store-path", vetting::AUDITS_COPY];
const VET_STEP: Step = Step { name: "vet", check: Check::Vetted(Run::plain("cargo", VET)) };
const UNUSED_STEP: Step =
    Step { name: "unused", check: Check::Unused(Run::plain("cargo-machete", &["--skip-target-dir"])) };
const UNMARKED: &str = "--ignore-gitleaks-allow";
const OWN_HISTORY: &str = "--log-opts=--full-history --text --diff-merges=remerge HEAD";
const SECRETS_STEP: Step = Step {
    name: "secrets",
    check: Check::Command(Run::plain(
        "gitleaks",
        &["dir", ".", "--no-banner", "--redact", "--verbose", UNMARKED, "--max-archive-depth", "2"],
    )),
};
const HISTORY_STEP: Step = Step {
    name: "history",
    check: Check::Command(Run::plain(
        "gitleaks",
        &["git", ".", "--no-banner", "--redact", "--verbose", UNMARKED, OWN_HISTORY],
    )),
};
const PRIVATE_STEP: Step = Step { name: "private", check: Check::Told(Told::Private) };
const STAGED_STEP: Step = Step { name: "staged", check: Check::Told(Told::Staged) };
const STAGED_SECRETS_STEP: Step = Step {
    name: "staged-secrets",
    check: Check::Command(Run::plain(
        "gitleaks",
        &["git", ".", "--pre-commit", "--staged", "--no-banner", "--redact", "--verbose", UNMARKED],
    )),
};

pub const STEPS: &[Step] = &[
    FORMAT_STEP,
    SEALED_STEP,
    TOOLS_STEP,
    Step {
        name: "lint",
        check: Check::Build(Run::plain("cargo", &["clippy", "--workspace", "--all-targets", "--locked"])),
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
    Step { name: "package", check: Check::Package(Packing::Made(PARCEL)) },
    Step {
        name: "packaged",
        check: Check::Package(Packing::Tried(Trial { parcel: PARCEL, tests: Run::plain("cargo", PACKAGED) })),
    },
];

pub const BAR: &[Step] = &[
    FORMAT_STEP,
    SEALED_STEP,
    TOOLS_STEP,
    Step { name: "guard", check: Check::Told(Told::Guard) },
    Step { name: "ratchet", check: Check::Told(Told::Ratchet) },
    Step {
        name: "ratchet-lint",
        check: Check::Build(Run {
            program: "cargo",
            arguments: &["clippy", "--locked", "--all-targets", "--no-deps"],
            environment: PLAIN,
            packages: ratchet::RATCHET,
        }),
    },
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

const BEYOND_THE_TREE: &[&str] = &["tools", "guard", "dependencies", "history", "private", "staged", "staged-secrets"];

pub const GATE: Gate<'static> = Gate { full: STEPS, bar: BAR, clock: &Wall };
