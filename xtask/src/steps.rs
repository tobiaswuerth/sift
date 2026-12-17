use std::path::Path;
use std::process::Command;

pub enum Check {
    Command {
        program: &'static str,
        arguments: &'static [&'static str],
        environment: &'static [(&'static str, &'static str)],
    },
    Structure,
}

pub struct Step {
    pub name: &'static str,
    pub check: Check,
}

impl Step {
    pub fn passed(&self, root: &Path, say: &mut dyn FnMut(&str)) -> bool {
        match &self.check {
            Check::Command { program, arguments, environment } => {
                let mut command = Command::new(program);
                command.args(*arguments).envs(environment.iter().copied()).current_dir(root);
                match command.status() {
                    Ok(status) => status.success(),
                    Err(error) => {
                        say(&format!("{program} did not start: {error}"));
                        false
                    }
                }
            }
            Check::Structure => {
                let faults = crate::structure(root);
                for fault in &faults {
                    say(fault);
                }
                faults.is_empty()
            }
        }
    }
}

const PLAIN: &[(&str, &str)] = &[];
const TESTS: &[&str] =
    &["llvm-cov", "nextest", "--workspace", "--locked", "--fail-under-lines", "100", "--show-missing-lines"];
const PACKAGE: &[&str] =
    &["install", "--path", "crates/cli", "--locked", "--root", "target/package", "--force", "--quiet"];
const PACKAGED: &[&str] = &["nextest", "run", "--package", "sift-cli", "--test", "smoke", "--locked"];

pub const STEPS: &[Step] = &[
    Step {
        name: "format",
        check: Check::Command { program: "cargo", arguments: &["fmt", "--all", "--check"], environment: PLAIN },
    },
    Step {
        name: "lint",
        check: Check::Command {
            program: "cargo",
            arguments: &["clippy", "--workspace", "--all-targets", "--locked"],
            environment: PLAIN,
        },
    },
    Step { name: "structure", check: Check::Structure },
    Step {
        name: "dependencies",
        check: Check::Command { program: "cargo", arguments: &["deny", "check"], environment: PLAIN },
    },
    Step {
        name: "unused",
        check: Check::Command { program: "cargo-machete", arguments: &["--skip-target-dir"], environment: PLAIN },
    },
    Step {
        name: "secrets",
        check: Check::Command {
            program: "gitleaks",
            arguments: &["dir", ".", "--no-banner", "--redact"],
            environment: PLAIN,
        },
    },
    Step { name: "tests", check: Check::Command { program: "cargo", arguments: TESTS, environment: PLAIN } },
    Step { name: "package", check: Check::Command { program: "cargo", arguments: PACKAGE, environment: PLAIN } },
    Step {
        name: "packaged",
        check: Check::Command {
            program: "cargo",
            arguments: PACKAGED,
            environment: &[("SIFT_PACKAGED", "target/package/bin/sift")],
        },
    },
];
