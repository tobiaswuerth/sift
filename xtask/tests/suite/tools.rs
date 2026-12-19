use std::process::Command;

use xtask::tools::{self, PINNED, Pinned};

use crate::Tested;

#[test]
fn a_tool_whose_version_line_holds_the_pinned_version_passes_and_another_is_named() -> Tested {
    let shown = String::from_utf8_lossy(&Command::new("cargo").arg("--version").output()?.stdout).trim().to_owned();
    let held = Pinned { program: "cargo", arguments: &["--version"], version: "cargo ", install: "rustup" };
    let other = Pinned { program: "cargo", arguments: &["--version"], version: "cargo 0.0.0", install: "rustup" };
    let absent = Pinned { program: "no-such-tool-for-the-gate", arguments: &[], version: "1", install: "fetch it" };
    let faults = tools::faults(&[held, other, absent]);
    assert_eq!(faults.first(), Some(&format!("cargo found `{shown}`, the gate is pinned to cargo 0.0.0: rustup")));
    let missing = faults.get(1).map_or("", String::as_str);
    assert!(missing.starts_with("no-such-tool-for-the-gate found `nothing ("));
    assert!(missing.ends_with("`, the gate is pinned to 1: fetch it"));
    assert_eq!(faults.len(), 2);
    Ok(())
}

#[test]
fn the_gate_pins_every_tool_it_runs_and_says_how_to_install_it() {
    let pinned: Vec<&str> = PINNED.iter().map(|tool| tool.version).collect();
    assert_eq!(
        pinned,
        [
            "cargo-nextest 0.9.152",
            "cargo-llvm-cov 0.9.2",
            "cargo-deny 0.22.1",
            "0.10.1",
            "cargo-mutants 27.1.0",
            "cargo-vet 0.10.5",
            "8.30.1"
        ]
    );
    assert_eq!(
        PINNED.iter().filter(|tool| tool.install.contains(tool.version.rsplit(' ').next().unwrap_or_default())).count(),
        7
    );
}

#[test]
fn a_version_counts_only_as_whole_words_in_the_first_line() {
    use xtask::tools::states;
    assert!(states("cargo-nextest 0.9.152 (abc 2026-01-01)", "cargo-nextest 0.9.152"));
    assert!(states("gitleaks version 8.30.1", "8.30.1"));
    assert!(!states("cargo-machete 0.10.12", "0.10.1"));
    assert!(!states("cargo-machete 10.10.1", "0.10.1"));
    assert!(!states("cargo-nextest 0.9.152", ""));
}
