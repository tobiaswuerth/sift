use std::path::Path;
use std::process::Command;

use crate::linux::{Linux, on_linux};
use crate::processes::{EnvPair, Run, WHOLE_TESTS, command, guarded, ran, told};
use crate::proof::Tool;
use crate::{private, proof, ratchet, seal, staged, structure, tools};

#[derive(Clone, Copy)]
pub enum Told {
    Structure,
    Sealed,
    Tools,
    Private,
    Staged,
}

impl Told {
    #[must_use]
    pub fn faults(self, root: &Path) -> Vec<String> {
        match self {
            Self::Structure => structure::faults(root),
            Self::Sealed => seal::faults(root),
            Self::Tools => tools::faults(tools::PINNED),
            Self::Private => private::faults(root),
            Self::Staged => staged::faults(root),
        }
    }
}

pub enum Check {
    Command(Run),
    Tests(Run),
    Told(Told),
    Ratchet,
    Linux(&'static str),
    Mutants,
    Attack,
}

pub struct Step {
    pub name: &'static str,
    pub check: Check,
}

pub struct Gate<'a> {
    pub full: &'a [Step],
    pub bar: &'a [Step],
}

fn ratcheted(root: &Path, say: &mut dyn FnMut(&str)) -> bool {
    let structured = told(&ratchet::faults(root, ratchet::RATCHET), say);
    let mut lint = Command::new("cargo");
    lint.args(ratchet::selected(&["clippy", "--locked", "--all-targets"], ratchet::RATCHET));
    let mut tests = Command::new("cargo");
    tests.args(ratchet::selected(TESTS, ratchet::RATCHET));
    structured && ran(&mut lint, root, say) && guarded(&mut tests, root, say)
}

impl Step {
    pub fn passed(&self, root: &Path, say: &mut dyn FnMut(&str)) -> bool {
        match &self.check {
            Check::Command(run) => ran(&mut command(run, root), root, say),
            Check::Tests(run) => guarded(&mut command(run, root), root, say),
            Check::Told(check) => told(&check.faults(root), say),
            Check::Ratchet => ratcheted(root, say),
            Check::Linux(program) => on_linux(&Linux { root, host: std::env::consts::OS, program }, say),
            Check::Mutants => proof::mutants(&Tool { root, mutate: &proof::cargo_mutants }, say),
            Check::Attack => proof::attack(root, say),
        }
    }
}

const PLAIN: &[EnvPair] = &[];
const TESTS: &[&str] = &["llvm-cov", "nextest", "--locked", "--fail-under-lines", "100", "--show-missing-lines"];
const PACKAGE: &[&str] =
    &["install", "--path", "crates/cli", "--locked", "--root", "target/package", "--force", "--quiet"];
const PACKAGED: &[&str] = &["nextest", "run", "--package", "sift-cli", "--locked", "smoke"];

const FORMAT_STEP: Step = Step {
    name: "format",
    check: Check::Command(Run { program: "cargo", arguments: &["fmt", "--all", "--check"], environment: PLAIN }),
};
const SEALED_STEP: Step = Step { name: "sealed", check: Check::Told(Told::Sealed) };
const TOOLS_STEP: Step = Step { name: "tools", check: Check::Told(Told::Tools) };
const DEPENDENCIES_STEP: Step = Step {
    name: "dependencies",
    check: Check::Command(Run { program: "cargo", arguments: &["deny", "check"], environment: PLAIN }),
};
const VET_STEP: Step = Step {
    name: "vet",
    check: Check::Command(Run { program: "cargo", arguments: &["vet", "--locked"], environment: PLAIN }),
};
const UNUSED_STEP: Step = Step {
    name: "unused",
    check: Check::Command(Run { program: "cargo-machete", arguments: &["--skip-target-dir"], environment: PLAIN }),
};
const SECRETS_STEP: Step = Step {
    name: "secrets",
    check: Check::Command(Run {
        program: "gitleaks",
        arguments: &["dir", ".", "--no-banner", "--redact"],
        environment: PLAIN,
    }),
};
const HISTORY_STEP: Step = Step {
    name: "history",
    check: Check::Command(Run {
        program: "gitleaks",
        arguments: &["git", ".", "--no-banner", "--redact"],
        environment: PLAIN,
    }),
};
const PRIVATE_STEP: Step = Step { name: "private", check: Check::Told(Told::Private) };
const STAGED_STEP: Step = Step { name: "staged", check: Check::Told(Told::Staged) };
const STAGED_SECRETS_STEP: Step = Step {
    name: "staged-secrets",
    check: Check::Command(Run {
        program: "gitleaks",
        arguments: &["git", ".", "--pre-commit", "--staged", "--no-banner", "--redact"],
        environment: PLAIN,
    }),
};

pub const STEPS: &[Step] = &[
    FORMAT_STEP,
    SEALED_STEP,
    TOOLS_STEP,
    Step {
        name: "lint",
        check: Check::Command(Run {
            program: "cargo",
            arguments: &["clippy", "--workspace", "--all-targets", "--locked"],
            environment: PLAIN,
        }),
    },
    Step { name: "structure", check: Check::Told(Told::Structure) },
    DEPENDENCIES_STEP,
    VET_STEP,
    UNUSED_STEP,
    SECRETS_STEP,
    HISTORY_STEP,
    PRIVATE_STEP,
    Step { name: "tests", check: Check::Tests(Run { program: "cargo", arguments: WHOLE_TESTS, environment: PLAIN }) },
    Step { name: "linux", check: Check::Linux("wsl") },
    Step { name: "mutants", check: Check::Mutants },
    Step { name: "attack", check: Check::Attack },
    Step { name: "package", check: Check::Command(Run { program: "cargo", arguments: PACKAGE, environment: PLAIN }) },
    Step {
        name: "packaged",
        check: Check::Command(Run {
            program: "cargo",
            arguments: PACKAGED,
            environment: &[EnvPair { name: "SIFT_PACKAGED", value: "target/package/bin/sift" }],
        }),
    },
];

pub const BAR: &[Step] = &[
    FORMAT_STEP,
    SEALED_STEP,
    TOOLS_STEP,
    Step { name: "ratchet", check: Check::Ratchet },
    DEPENDENCIES_STEP,
    VET_STEP,
    UNUSED_STEP,
    SECRETS_STEP,
    HISTORY_STEP,
    PRIVATE_STEP,
    STAGED_STEP,
    STAGED_SECRETS_STEP,
];

pub const GATE: Gate<'static> = Gate { full: STEPS, bar: BAR };
