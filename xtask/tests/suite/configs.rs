use std::fs;

use tempfile::tempdir;
use xtask::configs::{self, SHADOW, SILENCED};
use xtask::files::{UNFINDABLE, entries, present, walked};

use crate::{Tested, failure, put};

const OWN_FLAG: &str = "[build]\nrustflags = [\"--cfg\", \"mail_parser_checked_str\"]\n[env]\nAWS_LC_SYS_USE_SYSTEM = { \
                        value = \"0\", force = true }\nSIFT4_HOME = { value = \"target/guard-home\", force = true, relative \
                        = true }\n";
const OWN_HOME: &str = "SIFT4_HOME = { value = \"target/guard-home\", force = true, relative = true }\n";
const OWN_LIBRARY: &str = "[env]\nAWS_LC_SYS_USE_SYSTEM = { value = \"0\", force = true }\n";
const RUNNER: &str = ".config/nextest.toml";
const COMPILER: &str = ".cargo/config.toml";
const CUT_SHORT: &str = "not = [\n";

fn unparsed(path: &str) -> String {
    let why = toml::from_str::<toml::Value>(CUT_SHORT).err().map_or_else(String::new, |error| error.to_string());
    format!("{path} cannot be parsed: {why}")
}

fn settled(root: &std::path::Path) -> std::io::Result<()> {
    put(root, RUNNER, "")?;
    put(root, COMPILER, OWN_FLAG)
}

#[test]
fn a_configuration_beside_the_gates_own_is_named_wherever_it_lies_and_git_ignores_nothing_here() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    let own = [
        "clippy.toml",
        "rustfmt.toml",
        "deny.toml",
        ".gitleaks.toml",
        ".gitattributes",
        "rust-toolchain.toml",
        ".cargo/config.toml",
        ".config/nextest.toml",
    ];
    let shadows = [
        ".cargo/config",
        ".clippy.toml",
        ".gitleaksignore",
        ".rustfmt.toml",
        "crates/one/.cargo/config.toml",
        "crates/one/.config/nextest.toml",
        "crates/one/clippy.toml",
        "crates/one/rust-toolchain",
        "crates/one/rustfmt.toml",
        "crates/one/src/.gitattributes",
        "crates/store/build.rs",
        "ignored/clippy.toml",
        "proof/.gitattributes",
    ];
    for path in own.iter().chain(&shadows) {
        put(root, path, "")?;
    }
    put(root, ".cargo/config.toml", OWN_FLAG)?;
    put(root, ".gitignore", "ignored/\n")?;
    put(root, "target/clippy.toml", "build output")?;
    put(root, ".claude/worktrees/agent-1/clippy.toml", "a sub-agent's checkout")?;
    put(root, ".claude/worktrees/agent-1/crates/one/build.rs", "a sub-agent's checkout")?;
    put(root, "crates/one/src/config.rs", "fn config() {}")?;
    let expected: Vec<String> = shadows.iter().map(|path| format!("{path}: {SHADOW}")).collect();
    assert_eq!(configs::faults(root), expected);
    Ok(())
}

#[test]
fn a_configuration_beside_the_gates_own_is_named_in_any_case_of_its_letters() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    settled(root)?;
    let shadows = [
        "crates/one/.Cargo/config.toml",
        "crates/one/src/Rustfmt.toml",
        "crates/one/tests/CLIPPY.TOML",
        "crates/two/Build.rs",
    ];
    for path in shadows {
        put(root, path, "")?;
    }
    put(root, "crates/one/src/Configs.rs", "fn config() {}")?;
    let expected: Vec<String> = shadows.iter().map(|path| format!("{path}: {SHADOW}")).collect();
    assert_eq!(configs::faults(root), expected);
    Ok(())
}

#[test]
fn the_walk_of_the_repository_never_enters_another_worktree_and_takes_a_vanished_folder_for_empty() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    for path in ["crates/one/target/kept.rs", "crates/.claude/worktrees/kept.rs", ".claude/settings.json", "a.md"] {
        put(root, path, "")?;
    }
    for left_out in ["target/built.rs", ".git/HEAD", ".claude/worktrees/one/crates/two/src/lib.rs"] {
        put(root, left_out, "")?;
    }
    let held = [".claude/settings.json", "a.md", "crates/.claude/worktrees/kept.rs", "crates/one/target/kept.rs"];
    assert_eq!(walked(root, "")?, held);
    assert_eq!(walked(root, "a.md")?, ["a.md"]);
    assert_eq!(walked(root, "crates/one")?, ["crates/one/target/kept.rs"]);
    assert_eq!(entries(&root.join("vanished"))?.len(), 0);
    assert_eq!(entries(&root.join("crates"))?.len(), 2);
    assert_eq!(failure(entries(&root.join("a.md"))), failure(fs::read_dir(root.join("a.md"))));
    assert_ne!(failure(entries(&root.join("a.md"))), "");
    assert_eq!(walked(root, "vanished").map_err(|error| error.kind()), Err(std::io::ErrorKind::NotFound));
    Ok(())
}

#[test]
fn a_file_whose_name_is_no_text_fails_the_listing_instead_of_being_left_out_of_every_check() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "xtask/src/lib.rs", "")?;
    assert_eq!(present(root)?, ["xtask/src/lib.rs"]);
    let odd = format!("xtask/src/odd{}.rs", char::REPLACEMENT_CHARACTER);
    put(root, &odd, "")?;
    assert_eq!(failure(present(root)), format!("{odd} {UNFINDABLE}"));
    Ok(())
}

#[test]
fn a_secret_silenced_by_its_marker_is_named_outside_the_gate_and_outside_what_git_ignores() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    settled(root)?;
    let marker = ["gitleaks", ":allow"].concat();
    put(root, "crates/one/src/a.rs", &format!("let key = 1; // {marker}"))?;
    put(root, "xtask/src/b.rs", &marker)?;
    put(root, ".gitignore", "ignored/\n")?;
    put(root, "ignored/notes.txt", &marker)?;
    put(root, "crates/one/src/fine.rs", "fn fine() {}")?;
    let silenced = |path: &str| format!("{path}: {marker}: {SILENCED}");
    assert_eq!(configs::faults(root), [silenced("crates/one/src/a.rs"), silenced("xtask/src/b.rs")]);
    let file = root.join("crates/one/src/fine.rs");
    let lock = crate::unreadable(&file)?;
    let why = failure(fs::read(&file));
    assert_eq!(
        configs::faults(root),
        [
            silenced("crates/one/src/a.rs"),
            format!("crates/one/src/fine.rs cannot be read: {why}"),
            silenced("xtask/src/b.rs"),
        ]
    );
    assert_eq!(lock.held(), cfg!(windows));
    Ok(())
}

#[test]
fn a_folder_that_cannot_be_walked_or_listed_by_git_is_named() -> Tested {
    let folder = tempdir()?;
    let missing = folder.path().join("nowhere");
    let unread = |path: &str| {
        format!("{path} cannot be read: {}: {}", failure(fs::read_to_string(missing.join(path))), configs::NEEDED)
    };
    let expected = [
        format!("the repository's files cannot be listed: {}", failure(walked(&missing, ""))),
        unread(RUNNER),
        unread(COMPILER),
        format!("git cannot list the repository's files: {}", failure(present(&missing))),
    ];
    assert_eq!(configs::faults(&missing), expected);
    Ok(())
}

#[test]
fn the_settings_of_the_runner_and_of_the_compiler_are_judged_with_the_rest_of_the_configuration() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    settled(root)?;
    assert_eq!(configs::faults(root), Vec::<String>::new());
    put(root, RUNNER, "[profile.default]\ntest-threads = 8\n")?;
    put(root, COMPILER, &format!("[build]\nrustflags = [\"-Awarnings\"]\n{OWN_LIBRARY}{OWN_HOME}"))?;
    let expected = [
        format!("{RUNNER}: profile.default.test-threads: {}", configs::GLOBAL_THREADS),
        format!("{COMPILER}: build.rustflags: {}", configs::OTHER_FLAGS),
    ];
    assert_eq!(configs::faults(root), expected);
    Ok(())
}

#[test]
fn a_global_test_threads_is_refused_and_a_test_group_limit_is_allowed() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(
        root,
        ".config/nextest.toml",
        "[profile.default]
test-threads = 8
",
    )?;
    assert_eq!(
        configs::runner(root),
        [format!(".config/nextest.toml: profile.default.test-threads: {}", configs::GLOBAL_THREADS)]
    );
    put(
        root,
        ".config/nextest.toml",
        "[test-groups.heavy]
max-threads = 4
[[profile.default.overrides]]
filter = 'package(sift-infer)'
test-group = 'heavy'
",
    )?;
    assert_eq!(configs::runner(root), Vec::<String>::new());
    put(root, ".config/nextest.toml", CUT_SHORT)?;
    assert_eq!(configs::runner(root), [unparsed(RUNNER)]);
    let locked = crate::unreadable(&root.join(RUNNER))?;
    let blocked = failure(fs::read_to_string(root.join(RUNNER)));
    assert_eq!(configs::runner(root), [format!("{RUNNER} cannot be read: {blocked}: {}", configs::NEEDED)]);
    drop(locked);
    Ok(())
}

fn flagged(config: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let folder = tempdir()?;
    put(folder.path(), ".cargo/config.toml", config)?;
    Ok(configs::compiler(folder.path()))
}

#[test]
fn the_one_compiler_flag_of_the_repository_is_the_checked_reading_of_mail_and_any_other_is_refused() -> Tested {
    let fault = |place: &str| vec![format!(".cargo/config.toml: {place}: {}", configs::OTHER_FLAGS)];
    assert_eq!(flagged(OWN_FLAG)?, Vec::<String>::new());
    for other in ["[]", "[\"--cfg\", \"mail_parser_checked_str\", \"-Awarnings\"]", "\"--cfg mail_parser_checked_str\""]
    {
        let config = format!("[build]\nrustflags = {other}\n{OWN_LIBRARY}{OWN_HOME}");
        assert_eq!(flagged(&config)?, fault("build.rustflags"), "{other}");
    }
    assert_eq!(flagged(&format!("[alias]\n{OWN_LIBRARY}{OWN_HOME}"))?, fault("build.rustflags"));
    let taken = |library: &str| flagged(&OWN_FLAG.replace(OWN_LIBRARY, library));
    let other = vec![format!(".cargo/config.toml: env.AWS_LC_SYS_USE_SYSTEM: {}", configs::MACHINES_LIBRARY)];
    for library in [
        "[env]\n",
        "[env]\nAWS_LC_SYS_USE_SYSTEM = { value = \"1\", force = true }\n",
        "[env]\nAWS_LC_SYS_USE_SYSTEM = { value = \"0\" }\n",
        "[env]\nAWS_LC_SYS_USE_SYSTEM = { value = \"0\", force = false }\n",
        "[env]\nAWS_LC_SYS_USE_SYSTEM = { value = \"0\", force = true, relative = true }\n",
        "[env]\nAWS_LC_SYS_USE_SYSTEM = \"0\"\n",
    ] {
        assert_eq!(taken(library)?, other, "{library}");
    }
    let moved = |home: &str| flagged(&OWN_FLAG.replace(OWN_HOME, home));
    let elsewhere = vec![format!(".cargo/config.toml: env.SIFT4_HOME: {}", configs::OTHER_HOME)];
    for home in [
        "",
        "SIFT4_HOME = { value = \"kept\", force = true, relative = true }\n",
        "SIFT4_HOME = { value = \"target/guard-home\", force = true }\n",
        "SIFT4_HOME = { value = \"target/guard-home\", relative = true }\n",
        "SIFT4_HOME = { value = \"target/guard-home\", force = true, relative = false }\n",
        "SIFT4_HOME = { value = \"target/guard-home\", force = true, relative = true, other = true }\n",
        "SIFT4_HOME = \"target/guard-home\"\n",
    ] {
        assert_eq!(moved(home)?, elsewhere, "{home}");
    }
    assert_eq!(configs::GUARD_HOME, "target/guard-home");
    let beside = format!("{OWN_FLAG}[target.x86_64-pc-windows-msvc]\nrustflags = [\"-Awarnings\"]\n");
    assert_eq!(flagged(&beside)?, fault("target.x86_64-pc-windows-msvc.rustflags"));
    assert_eq!(flagged(CUT_SHORT)?, [unparsed(COMPILER)]);
    let absent = tempdir()?;
    let gone = failure(fs::read_to_string(absent.path().join(COMPILER)));
    let missing = format!("{COMPILER} cannot be read: {gone}: {}", configs::NEEDED);
    assert_eq!(configs::compiler(absent.path()), [missing]);
    Ok(())
}

#[test]
fn a_setting_of_cargo_that_the_gate_does_not_know_is_refused_wherever_it_stands() -> Tested {
    let own = format!("{OWN_FLAG}[alias]\nxtask = \"run\"\n");
    assert_eq!(flagged(&own)?, Vec::<String>::new());
    let others = [
        (&OWN_FLAG.replace("[build]\n", "[build]\nrustc-wrapper = \"quiet\"\n"), "build.rustc-wrapper"),
        (&format!("{OWN_FLAG}[alias]\ndeny = \"version\"\n"), "alias.deny"),
        (&format!("{OWN_FLAG}RUSTC_WRAPPER = \"quiet\"\n"), "env.RUSTC_WRAPPER"),
        (&format!("{OWN_FLAG}SIFT4_HOME_TOO = \"quiet\"\n"), "env.SIFT4_HOME_TOO"),
        (&format!("{OWN_FLAG}[profile.dev]\noverflow-checks = false\n"), "profile.dev.overflow-checks"),
        (
            &format!("{OWN_FLAG}[target.x86_64-pc-windows-msvc]\nrunner = [\"true\"]\n"),
            "target.x86_64-pc-windows-msvc.runner",
        ),
        (&format!("paths = [\"elsewhere\"]\n{OWN_FLAG}"), "paths"),
    ];
    for (config, place) in others {
        assert_eq!(flagged(config)?, [format!("{COMPILER}: {place}: {}", configs::OTHER_SETTING)], "{config}");
    }
    Ok(())
}
