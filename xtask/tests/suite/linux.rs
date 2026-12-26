use std::path::Path;

use tempfile::tempdir;
use xtask::linux::{
    Exported, FOREIGN, Linux, NATIVE, UNJUDGED_SETTINGS, UNMOUNTED, call, checked, cleared, libraries, mounted,
    on_linux, pinned, quoted, script, settled, unswayed,
};
use xtask::steps::{Check, STEPS, Step};
use xtask::tools::Pinned;

use crate::parcel::scripted;
use crate::steps::passed;
use crate::{Heard, Tested, fail, heard, pass, put};

const ABSENT: &str = "no-such-program-for-the-gate";
const MADE_UP: &str = "Q:/work/one";

fn started(root: &Path, host: &str) -> Heard {
    heard(|say| on_linux(&Linux { root, host, program: ABSENT, libraries: &[] }, say))
}

fn exported(settings: &str) -> Option<&str> {
    settings.split(' ').find(|word| word.starts_with("CARGO_TARGET_DIR="))
}

#[test]
fn the_linux_step_runs_in_wsl_from_a_windows_drive_and_passes_on_a_linux_host() -> Tested {
    assert_eq!(mounted(Path::new("D:\\work\\sift")), Some("/mnt/d/work/sift".to_owned()));
    assert_eq!(mounted(Path::new("relative/folder")), None);
    assert_eq!(mounted(Path::new("AB:/work")), None);
    let folder = tempdir()?;
    assert_eq!(started(folder.path(), "linux"), pass(&[NATIVE]));
    assert_eq!(started(Path::new("relative"), "windows"), fail(&[UNMOUNTED]));
    let step = Step { name: "linux", check: Check::Linux(ABSENT) };
    let expected_green = std::env::consts::OS == "linux";
    assert_eq!(passed(&step, folder.path()).green, expected_green);
    let absent = started(Path::new(MADE_UP), "windows");
    assert!(!absent.green);
    assert!(absent.said.first().is_some_and(|said| said.starts_with(&format!("{ABSENT} did not start: "))));
    Ok(())
}

#[test]
fn the_linux_step_refuses_a_worktree_whose_git_folder_only_windows_finds() -> Tested {
    let folder = tempdir()?;
    put(folder.path(), ".git", "gitdir: Q:/work/one/.git/worktrees/two\n")?;
    assert_eq!(started(folder.path(), "windows"), fail(&[FOREIGN]));
    for followed in ["/mnt/q/work/one/.git/worktrees/two", "../one/.git/worktrees/two"] {
        put(folder.path(), ".git", &format!("gitdir: {followed}\n"))?;
        assert_ne!(started(folder.path(), "windows").said, [FOREIGN], "{followed}");
    }
    Ok(())
}

#[test]
fn the_linux_step_lints_tests_packs_tries_and_mutates_the_tree_it_was_started_for() {
    let said = script("/mnt/q/work", &[]);
    let before = format!("{} && cd '/mnt/q/work' && {} && ", settled("/mnt/q/work", &[]), pinned());
    assert_eq!(
        said.strip_prefix(&before),
        Some(
            "cargo clippy --workspace --all-targets --locked && cargo xtask gate tests package packaged && cargo build --locked \
             --package sift-infer --bin sift-model --package sift-convert --bin sift-convert && cargo xtask mutants unix"
        )
    );
    for named in ["tests", "package", "packaged"] {
        assert!(STEPS.iter().any(|step| step.name == named), "{named}");
    }
}

#[test]
fn wsl_is_called_with_that_script_and_a_shell_that_reads_no_profile() {
    let libraries = [Exported { variable: "ORT_DYLIB_PATH", path: "/mnt/q/runtime/libexample.so".to_owned() }];
    let called = call(
        &Linux { root: Path::new(MADE_UP), host: "windows", program: "wsl", libraries: &libraries },
        "/mnt/q/work/one",
    );
    let words: Vec<String> = called.get_args().map(|word| word.to_string_lossy().into_owned()).collect();
    assert_eq!(called.get_program(), "wsl");
    assert_eq!(words, ["-e", "bash", "--noprofile", "--norc", "-c", &script("/mnt/q/work/one", &libraries)]);
}

#[test]
fn each_tree_has_a_build_folder_of_its_own_on_linux_so_that_none_runs_what_another_built() {
    let (one, two) = (settled("/mnt/q/work/one", &[]), settled("/mnt/q/work/two", &[]));
    assert_ne!(exported(&one), exported(&two));
    assert_eq!(exported(&one), exported(&settled("/mnt/q/work/one", &[])));
}

#[test]
fn the_linux_step_checks_each_linux_tool_at_its_pinned_version() {
    let checks = pinned();
    let named = |version: &&str| checks.contains(&format!("{version} is not installed in WSL"));
    let every = xtask::tools::PINNED.iter().map(|tool| tool.version);
    assert_eq!(
        every.filter(named).collect::<Vec<_>>(),
        [
            "rustc 1.100.1 (20ddd0171 2026-11-25)",
            "cargo 1.100.1 (3acc79c0c 2026-11-05)",
            "clippy 0.1.100 (20ddd01716 2026-11-25)",
            "cargo-nextest 0.9.152",
            "cargo-llvm-cov 0.9.2",
            "cargo-mutants 27.1.0",
            "cargo-vet 0.10.5"
        ]
    );
}

#[test]
fn a_tool_of_another_version_is_refused_in_wsl_as_on_windows_also_a_pre_release_of_the_pinned_one() -> Tested {
    for (said, held) in [
        (&["example 1.2.3"], true),
        (&["example 1.2.3 abc 2026-01-01"], true),
        (&["example 1.2.3-rc.1"], false),
        (&["example 1.2.30"], false),
        (&["another-example 1.2.3"], false),
        (&[""], false),
    ] {
        let tool = Pinned { program: "echo", arguments: said, version: "example 1.2.3", install: "fetch it" };
        let ran = scripted(&format!("WSL_DISTRO_NAME=Harbor; {}", checked(&tool))).output()?;
        let told = String::from_utf8_lossy(&ran.stdout).trim().to_owned();
        let missing = "example 1.2.3 is not installed in WSL (Harbor): fetch it";
        assert_eq!((ran.status.success(), told.as_str()), (held, if held { "" } else { missing }), "{said:?}");
        assert_eq!(xtask::tools::states(said.concat().as_str(), tool.version), held, "{said:?}");
    }
    Ok(())
}

#[test]
fn a_folder_with_an_apostrophe_reaches_the_shell_as_it_is() -> Tested {
    let folder = "/mnt/q/the harbor's work";
    let ran = scripted(&format!("printf %s {}", quoted(folder))).output()?;
    assert_eq!(String::from_utf8_lossy(&ran.stdout), folder);
    let library = Exported { variable: "ORT_DYLIB_PATH", path: format!("{folder}/libexample.so") };
    let said = script(folder, &[library]);
    let (place, path) = (quoted(folder), quoted("/mnt/q/the harbor's work/libexample.so"));
    for named in
        [format!(" CLIPPY_CONF_DIR={place} "), format!(" && cd {place} && "), format!(" ORT_DYLIB_PATH={path} ")]
    {
        assert!(said.contains(&named), "{named} in {said}");
    }
    Ok(())
}

#[test]
fn wsl_is_handed_each_library_of_linux_under_the_name_that_the_tests_there_ask_for() {
    let named = |variable: &str| (variable != "PDFIUM_DYLIB_PATH_LINUX").then(|| format!("the value of {variable}"));
    let handed: Vec<String> =
        libraries(&named).into_iter().map(|library| format!("{}={}", library.variable, library.path)).collect();
    assert_eq!(handed, ["ORT_DYLIB_PATH=the value of ORT_DYLIB_PATH_LINUX"]);
    assert_eq!(libraries(&|variable| Some(variable.to_owned())).len(), xtask::tools::LIBRARIES.len());
}

#[test]
fn the_linux_step_hands_the_runtime_of_wsl_to_its_tests_and_names_none_without_one() {
    let key = xtask::seal::hashed(b"/mnt/q/work");
    let plain = format!(
        "{} && {} && export PATH=\"$HOME/.cargo/bin:$PATH\" CARGO_TARGET_DIR=\"$HOME/.cache/sift4-target-{key}\" CLIPPY_CONF_DIR='/mnt/q/work' CARGO_ENCODED_RUSTFLAGS=$'--cfg\\x1fmail_parser_checked_str' RUSTC_WRAPPER= RUSTC_WORKSPACE_WRAPPER= LLVM_PROFILE_FILE_NAME='sift-%m-%p.profraw' ORT_DISABLE_TELEMETRY=1 AWS_LC_SYS_USE_SYSTEM=0",
        cleared(),
        unswayed("/mnt/q/work")
    );
    assert_eq!(settled("/mnt/q/work", &[]), plain);
    let kept =
        "CARGO_BUILD_JOBS*|CARGO_HOME*|CARGO_HTTP_*|CARGO_NET_*|CARGO_TARGET_DIR*|CARGO_TERM_*|NEXTEST_TEST_THREADS*";
    let gone = "ARFLAGS*|AR_*|AWS_LC_SYS*|CARGO*|__CARGO*|CC_*|CFLAGS*|CLIPPY*|CPPFLAGS*|CRATE_CC*|CXXFLAGS*|CXX_*|GITLEAKS*|\
                HOST_*|LLVM_COV*|LLVM_PROFDATA*|NEXTEST*|RANLIB_*|RUSTC*|RUSTDOC*|RUSTFLAGS*|RUSTFMT*|RUST_*|SIFT*|TARGET_*|AR|CC|\
                CL|CXX|LINK|RANLIB|_CL_|_LINK_|RUSTUP_TOOLCHAIN";
    let clearing =
        format!("for each in $(compgen -e); do case \"$each\" in {kept}) ;; {gone}) unset \"$each\";; esac; done");
    assert_eq!(cleared(), clearing);
    let judging = format!(
        "{{ judge() {{ for name in config.toml config; do if [ -e \"$1/$name\" ]; then echo \"$1/$name {UNJUDGED_SETTINGS}\"; \
         exit 1; fi; done; }}; judge \"${{CARGO_HOME:-$HOME/.cargo}}\"; at='/mnt/q/it'\\''s'; while [ \"$at\" != / ]; do \
         at=$(dirname \"$at\"); judge \"$at/.cargo\"; done; }}"
    );
    assert_eq!(unswayed("/mnt/q/it's"), judging);
    let runtime = Exported { variable: "ORT_DYLIB_PATH", path: "/mnt/q/runtime/libexample.so".to_owned() };
    let named = format!("{plain} ORT_DYLIB_PATH='/mnt/q/runtime/libexample.so'");
    assert_eq!(settled("/mnt/q/work", std::slice::from_ref(&runtime)), named);
    let pdf = Exported { variable: "PDFIUM_DYLIB_PATH", path: "/mnt/q/pdf/libexample.so".to_owned() };
    let both = format!("{named} PDFIUM_DYLIB_PATH='/mnt/q/pdf/libexample.so'");
    assert_eq!(settled("/mnt/q/work", &[runtime, pdf]), both);
}
