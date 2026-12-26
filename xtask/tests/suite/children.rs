use xtask::bans::{self, Ban, STARTED, Scope};
use xtask::children::{CHANNEL, REPOSITORY_NAMING, REPOSITORY_READERS, TURN_ABOVE, program, started};
use xtask::paths;

use crate::source;

fn kept_from(name: &str, inherited: &[&str]) -> Vec<String> {
    let made = started(name, inherited.iter().map(Into::into));
    let gone = made.get_envs().filter(|(_, value)| value.is_none());
    let mut names: Vec<String> = gone.map(|(variable, _)| variable.to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

#[test]
fn a_program_the_gate_starts_does_not_learn_which_repository_the_commit_is_in_unless_it_reads_it() {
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
        "GIT_OBJECT_DIRECTORY",
        "GIT_PREFIX",
        "GIT_REPLACE_REF_BASE",
        "GIT_SHALLOW_FILE",
        "GIT_WORK_TREE",
        "SIFT_GATE_TURN",
    ];
    for blind in ["cargo", "rustc", "wsl", "cargo-machete", "/fictional/bin/llvm-cov", "gitleaks-like", "not-git"] {
        assert_eq!(kept_from(blind, &["PATH"]), naming, "{blind}");
    }
    assert_eq!(REPOSITORY_READERS, ["git", "gitleaks"]);
    for reader in REPOSITORY_READERS {
        assert_eq!(kept_from(reader, &["PATH"]), [TURN_ABOVE], "{reader}");
    }
    assert_eq!(REPOSITORY_NAMING.len(), 15);
    assert_eq!(program("cargo").get_program(), "cargo");
}

const SWAYING: [&str; 64] = [
    "CARGO_NET_OFFLINE",
    "CPATH",
    "CPLUS_INCLUDE_PATH",
    "C_INCLUDE_PATH",
    "INCLUDE",
    "LIB",
    "LIBPATH",
    "LIBRARY_PATH",
    "VCINSTALLDIR",
    "VCTOOLSINSTALLDIR",
    "VCTOOLSVERSION",
    "VISUALSTUDIOVERSION",
    "VSCMD_ARG_TGT_ARCH",
    "VSINSTALLDIR",
    "WINDOWSSDKDIR",
    "WINDOWSSDKVERSION",
    "AR",
    "ARFLAGS",
    "AR_x86_64_pc_windows_msvc",
    "AWS_LC_SYS_CFLAGS",
    "AWS_LC_SYS_USE_SYSTEM_x86_64_pc_windows_msvc",
    "CARGO",
    "CARGO_BUILD_RUSTC",
    "CARGO_BUILD_TARGET_DIR",
    "CARGO_ENCODED_RUSTDOCFLAGS",
    "CARGO_LLVM_COV_TARGET_DIR",
    "CARGO_MUTANTS_JOBS",
    "CARGO_PROFILE_RELEASE_LTO",
    "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER",
    "CC",
    "CC_x86_64-pc-windows-msvc",
    "CFLAGS",
    "CL",
    "CLIPPY_ARGS",
    "CPPFLAGS",
    "CRATE_CC_NO_DEFAULTS",
    "CXX",
    "CXXFLAGS_x86_64-pc-windows-msvc",
    "CXX_x86_64_unknown_linux_gnu",
    "GITLEAKS_CONFIG",
    "GITLEAKS_CONFIG_TOML",
    "HOST_CFLAGS",
    "LINK",
    "LLVM_COV",
    "LLVM_PROFDATA_FLAGS",
    "NEXTEST_NO_TESTS",
    "NEXTEST_PROFILE",
    "NEXTEST_RETRIES",
    "RANLIB",
    "RANLIB_x86_64_unknown_linux_gnu",
    "RUSTC",
    "RUSTC_BOOTSTRAP",
    "RUSTDOCFLAGS",
    "RUSTFLAGS",
    "RUSTFMT",
    "RUST_TEST_THREADS",
    "SIFT4_IDLE_S",
    "SIFT_PACKAGED",
    "SIFT_SEED",
    "SIFT_TEST_MODEL",
    "TARGET_CC",
    "_CL_",
    "_LINK_",
    "__CARGO_DEFAULT_LIB_METADATA",
];

#[test]
fn a_variable_that_changes_what_a_tool_builds_or_says_does_not_reach_a_program_the_gate_starts() {
    let mut expected: Vec<&str> = SWAYING.into_iter().chain([TURN_ABOVE]).collect();
    expected.sort_unstable();
    assert_eq!(kept_from("git", &SWAYING), expected);
    assert_eq!(kept_from("git", &["nextest_retries"]), [TURN_ABOVE, "nextest_retries"]);
}

#[test]
fn a_name_that_only_begins_like_one_of_the_c_build_is_inherited_and_the_cryptography_is_built_from_source() {
    let alike =
        ["ARCH", "CCACHE_DIR", "CLAUDE_CODE", "CLICOLOR", "CXXSTDLIB", "HOSTNAME", "LINKER", "RANLIBS", "TARGETS"];
    assert_eq!(kept_from("git", &["INCLUDES", "LIBS", "LIBPATHS", "VSCODE_PID", "WINDOWSSDKDIRS"]), [TURN_ABOVE]);
    assert_eq!(kept_from("git", &alike), [TURN_ABOVE]);
    let set = |name: &str| {
        let made = started(name, std::iter::empty());
        made.get_envs()
            .find(|(variable, _)| *variable == "AWS_LC_SYS_USE_SYSTEM")
            .and_then(|(_, value)| value.map(ToOwned::to_owned))
    };
    assert_eq!(["cargo", "git"].map(set), [Some("0".into()), Some("0".into())]);
}

#[test]
fn a_variable_that_says_where_things_lie_how_many_run_or_how_the_network_is_reached_is_inherited() {
    let harmless = [
        "CARGO_BUILD_JOBS",
        "CARGO_HOME",
        "CARGO_HTTP_PROXY",
        "CARGO_NET_GIT_FETCH_WITH_CLI",
        "CARGO_NET_RETRY",
        "CARGO_NET_SSH_KNOWN_HOSTS",
        "CARGO_TARGET_DIR",
        "CARGO_TERM_COLOR",
        "LLVM_PROFILE_FILE",
        "NEXTEST_TEST_THREADS",
        "ORT_DYLIB_PATH",
        "PATH",
        "PDFIUM_DYLIB_PATH",
        "RUSTUP_HOME",
        "SystemRoot",
    ];
    assert_eq!(kept_from("git", &harmless), [TURN_ABOVE]);
}

#[test]
fn a_program_the_gate_starts_is_kept_from_what_this_process_inherited() {
    let made = program("cargo");
    let gone: Vec<_> = made.get_envs().filter(|(_, value)| value.is_none()).map(|(name, _)| name).collect();
    assert!(gone.contains(&"CARGO_MANIFEST_DIR".as_ref()), "{gone:?}");
}

#[test]
fn a_program_the_gate_starts_runs_the_toolchain_that_the_repository_pins() -> Result<(), std::io::Error> {
    let held = std::fs::read_to_string(crate::real_root().join("rust-toolchain.toml"))?;
    assert!(held.contains(&format!("channel = \"{CHANNEL}\"")), "{held}");
    for name in ["cargo", "rustc", "cargo-machete"] {
        let made = started(name, ["RUSTUP_TOOLCHAIN".into()].into_iter());
        let chosen = made.get_envs().find(|(variable, _)| *variable == "RUSTUP_TOOLCHAIN");
        assert_eq!(chosen.and_then(|(_, value)| value), Some(CHANNEL.as_ref()), "{name}");
    }
    Ok(())
}

#[test]
fn a_program_the_gate_starts_has_the_telemetry_of_the_model_runtime_turned_off() {
    for name in ["cargo", "git", "wsl"] {
        let made = program(name);
        let silenced = made.get_envs().find(|(variable, _)| *variable == "ORT_DISABLE_TELEMETRY");
        assert_eq!(silenced.and_then(|(_, value)| value), Some("1".as_ref()), "{name}");
    }
}

#[test]
fn a_program_the_gate_starts_builds_with_the_one_compiler_flag_of_the_repository() -> Result<(), std::io::Error> {
    let held = std::fs::read_to_string(crate::real_root().join(".cargo").join("config.toml"))?;
    assert!(held.contains("rustflags = [\"--cfg\", \"mail_parser_checked_str\"]"), "{held}");
    for name in ["cargo", "rustc", "wsl"] {
        let made = program(name);
        let flags = made.get_envs().find(|(variable, _)| *variable == "CARGO_ENCODED_RUSTFLAGS");
        assert_eq!(flags.and_then(|(_, value)| value), Some("--cfg\u{1f}mail_parser_checked_str".as_ref()), "{name}");
    }
    Ok(())
}

#[test]
fn the_gate_starts_a_program_in_one_module_only_under_any_name_an_import_gives() {
    let plain = "use std::process::Command;\nfn start() { Command::new(\"cargo\"); }";
    let renamed = "use std::process::Command as Starter;\nfn start() {\n    Starter::new(\"cargo\");\n}";
    let spelled = "fn start() { std::process::Command::new(\"cargo\"); }";
    let typed = "use std::process::Command;\nfn run(command: &mut Command) { command.arg(\"--version\"); }";
    let sources = [
        source("xtask/src/children.rs", plain),
        source("xtask/src/coverage.rs", typed),
        source("xtask/src/linux.rs", renamed),
        source("xtask/src/steps.rs", plain),
        source("xtask/src/tools.rs", spelled),
        source("xtask/tests/suite/main.rs", plain),
    ];
    let trees = xtask::syntax::parse(&sources);
    let expected = [
        format!("xtask/src/linux.rs:3: std::process::Command::new: {STARTED}"),
        format!("xtask/src/steps.rs:2: std::process::Command::new: {STARTED}"),
        format!("xtask/src/tools.rs:1: std::process::Command::new: {STARTED}"),
    ];
    assert_eq!(paths::faults(&trees.parsed, bans::BANS, Scope::Product), expected);
}

#[test]
fn a_name_another_module_or_a_type_gives_the_starting_of_a_program_hides_it_from_no_one() {
    let sources = [
        source("xtask/src/children.rs", "pub use std::process::Command;"),
        source(
            "xtask/src/held.rs",
            "pub use std::process::Command as Starter;\npub type Begun = Starter;\npub mod deep {\n    pub use super::Begun as Deep;\n}",
        ),
        source("xtask/src/a.rs", "use crate::held::Starter;\nfn f() { Starter::new(\"cargo\"); }"),
        source("xtask/src/b.rs", "use crate::held as kept;\nfn f() { kept::Begun::new(\"cargo\"); }"),
        source("xtask/src/c.rs", "use crate::held::deep;\nfn f() { deep::Deep::new(\"cargo\"); }"),
        source(
            "xtask/src/d.rs",
            "type Begun = std::process::Command;\nfn f(pair: Pair) { Begun::new(\"cargo\"); }\ntype Pair = [u8; 2];",
        ),
        source("xtask/src/e.rs", "use std::process::Command;\nfn f() { <Command>::new(\"cargo\"); }"),
        source("xtask/src/e/deep.rs", "fn f() { super::super::held::Starter::new(\"cargo\"); }"),
        source(
            "xtask/src/i.rs",
            "fn f() { below::Handed::new(\"cargo\"); }\nfn g() { self::below::Handed::new(\"cargo\"); }",
        ),
        source("xtask/src/i/below.rs", "pub use std::process::Command as Handed;"),
        source("xtask/src/f.rs", "use crate::children::Command;\nfn f() { Command::new(\"cargo\"); }"),
        source("xtask/src/g.rs", "use std::process as run;\nuse run::Command as Go;\nfn f() { Go::new(\"cargo\"); }"),
        source(
            "xtask/src/g/deep.rs",
            "fn f() { use std::process as run; use run::Command as Go; Go::new(\"cargo\"); }",
        ),
        source("xtask/src/h.rs", "use crate::held::Other;\nfn f() { Other::new(\"cargo\"); held::Starter::new(1); }"),
        source("crates/one/src/a.rs", "use xtask::held::Starter;\nfn f() { Starter::new(\"cargo\"); }"),
    ];
    let trees = xtask::syntax::parse(&sources);
    let expected: Vec<String> = [
        "a.rs:2",
        "b.rs:2",
        "c.rs:2",
        "d.rs:2",
        "e.rs:2",
        "e/deep.rs:1",
        "i.rs:1",
        "i.rs:2",
        "f.rs:2",
        "g.rs:3",
        "g/deep.rs:1",
    ]
    .iter()
    .map(|place| format!("xtask/src/{place}: std::process::Command::new: {STARTED}"))
    .collect();
    let gate: Vec<Ban> = bans::BANS.iter().filter(|ban| ban.within == "xtask/").copied().collect();
    assert_eq!(paths::faults(&trees.parsed, &gate, Scope::Product), expected);
}

#[test]
fn names_that_stand_for_each_other_in_a_circle_come_to_an_end() {
    let sources = [
        source("xtask/src/a.rs", "pub use crate::b::Turning;\npub use self::Grown::Grown;"),
        source("xtask/src/b.rs", "pub use crate::a::Turning;\nfn f() { Turning::new(); crate::a::Grown::new(); }"),
    ];
    let trees = xtask::syntax::parse(&sources);
    assert_eq!(paths::faults(&trees.parsed, bans::BANS, Scope::Product), Vec::<String>::new());
}

#[test]
fn every_program_the_gate_starts_reads_the_objects_of_git_as_they_were_written() {
    let set = |name: &str| {
        let made = started(name, ["GIT_NO_REPLACE_OBJECTS".into()].into_iter());
        made.get_envs()
            .find(|(variable, _)| *variable == "GIT_NO_REPLACE_OBJECTS")
            .and_then(|(_, value)| value.map(ToOwned::to_owned))
    };
    assert_eq!(["cargo", "git", "gitleaks"].map(set), [Some("1".into()), Some("1".into()), Some("1".into())]);
}
