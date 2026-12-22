use std::process::Command;

use xtask::tools::{self, PINNED, Pinned};

const HELD_HASH: &str = "bf1e847c34d7990e6da83e4d3f557a6fa05aa98fc2d96bb39937f369785557cc";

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

#[test]
fn a_library_named_by_its_variable_passes_only_with_a_pinned_hash() -> Tested {
    use xtask::tools::{Library, fingerprint, library_faults};
    let folder = tempfile::tempdir()?;
    let library = folder.path().join("runtime.bin");
    std::fs::write(&library, b"an example runtime")?;
    let held = fingerprint(b"an example runtime");
    assert_eq!(held, "bf1e847c34d7990e6da83e4d3f557a6fa05aa98fc2d96bb39937f369785557cc");
    let pinned = Library { variable: "EXAMPLE_RUNTIME", hashes: &["0000", HELD_HASH], install: "unpack it" };
    assert_eq!(library_faults(&pinned, Some(&library)), Vec::<String>::new());
    assert_eq!(library_faults(&pinned, None), ["EXAMPLE_RUNTIME is not set: unpack it"]);
    let other = Library { hashes: &["0000"], ..pinned };
    let shown = library.display();
    let wrong = format!(
        "EXAMPLE_RUNTIME names {shown}, which is not the library the gate is pinned to (its hash is {held}): unpack it"
    );
    assert_eq!(library_faults(&other, Some(&library)), [wrong]);
    let absent = folder.path().join("absent.bin");
    let unread = library_faults(&pinned, Some(&absent));
    assert_eq!(unread.len(), 1);
    assert_eq!(
        unread
            .first()
            .map(|fault| fault
                .starts_with(&format!("EXAMPLE_RUNTIME names {}, which cannot be read (", absent.display()))),
        Some(true)
    );
    Ok(())
}

#[test]
fn the_runtime_is_checked_for_this_host_and_on_windows_also_for_wsl_on_a_windows_drive() {
    use xtask::tools::{RUNTIME, RUNTIME_LINUX, RUNTIME_PAIR, paired_faults};
    let unset = |library: &xtask::tools::Library| format!("{} is not set: {}", library.variable, library.install);
    assert_eq!(paired_faults(&RUNTIME_PAIR, "linux", None, None), [unset(&RUNTIME)]);
    assert_eq!(paired_faults(&RUNTIME_PAIR, "windows", None, None), [unset(&RUNTIME), unset(&RUNTIME_LINUX)]);
    let elsewhere = format!(
        "ORT_DYLIB_PATH_LINUX names /opt/runtime/libexample.so, which WSL does not see on a Windows drive (/mnt/d/...): {}",
        RUNTIME_LINUX.install
    );
    assert_eq!(
        paired_faults(&RUNTIME_PAIR, "windows", None, Some("/opt/runtime/libexample.so")).get(1),
        Some(&elsewhere)
    );
    let shared = format!(
        "ORT_DYLIB_PATH_LINUX names /mnt/wsl/runtime/libexample.so, which WSL does not see on a Windows drive (/mnt/d/...): {}",
        RUNTIME_LINUX.install
    );
    assert_eq!(
        paired_faults(&RUNTIME_PAIR, "windows", None, Some("/mnt/wsl/runtime/libexample.so")).get(1),
        Some(&shared)
    );
    let mapped = paired_faults(&RUNTIME_PAIR, "windows", None, Some("/mnt/q/example/libexample.so"));
    let unread = "ORT_DYLIB_PATH_LINUX names Q:/example/libexample.so, which cannot be read (";
    assert_eq!(mapped.get(1).map(|fault| fault.starts_with(unread)), Some(true));
}

#[test]
fn the_pdf_library_is_pinned_like_the_runtime_and_checked_under_its_own_variables() {
    use xtask::tools::{LIBRARIES, PDF, PDF_LINUX, PDF_PAIR, paired_faults};
    let unset = |library: &xtask::tools::Library| format!("{} is not set: {}", library.variable, library.install);
    assert_eq!(paired_faults(&PDF_PAIR, "linux", None, None), [unset(&PDF)]);
    assert_eq!(paired_faults(&PDF_PAIR, "windows", None, None), [unset(&PDF), unset(&PDF_LINUX)]);
    let variables: Vec<&str> =
        LIBRARIES.iter().flat_map(|paired| [paired.here.variable, paired.linux.variable]).collect();
    assert_eq!(variables, ["ORT_DYLIB_PATH", "ORT_DYLIB_PATH_LINUX", "PDFIUM_DYLIB_PATH", "PDFIUM_DYLIB_PATH_LINUX"]);
    assert_eq!((PDF.hashes.len(), PDF_LINUX.hashes.len()), (2, 1));
    assert_eq!(PDF.hashes.get(1), PDF_LINUX.hashes.first());
}
