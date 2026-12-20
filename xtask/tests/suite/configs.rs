use std::fs;

use tempfile::tempdir;
use xtask::configs::{self, SHADOW, SILENCED};

use crate::{Tested, failure, put};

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
        "crates/store/build.rs",
        "ignored/clippy.toml",
    ];
    for path in own.iter().chain(&shadows) {
        put(root, path, "")?;
    }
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
fn a_secret_silenced_by_its_marker_is_named_outside_the_gate_and_outside_what_git_ignores() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    let marker = ["gitleaks", ":allow"].concat();
    put(root, "crates/one/src/a.rs", &format!("let key = 1; // {marker}"))?;
    put(root, "xtask/src/b.rs", &marker)?;
    put(root, ".gitignore", "ignored/\n")?;
    put(root, "ignored/notes.txt", &marker)?;
    put(root, "crates/one/src/fine.rs", "fn fine() {}")?;
    assert_eq!(configs::faults(root), [format!("crates/one/src/a.rs: {marker}: {SILENCED}")]);
    let file = root.join("crates/one/src/fine.rs");
    let lock = crate::unreadable(&file)?;
    let why = failure(fs::read(&file));
    assert_eq!(
        configs::faults(root),
        [format!("crates/one/src/a.rs: {marker}: {SILENCED}"), format!("crates/one/src/fine.rs cannot be read: {why}")]
    );
    assert_eq!(lock.held(), cfg!(windows));
    Ok(())
}

#[test]
fn a_folder_that_cannot_be_walked_or_listed_by_git_is_named() -> Tested {
    let folder = tempdir()?;
    let missing = folder.path().join("nowhere");
    let found = configs::faults(&missing);
    assert_eq!(found.len(), 2);
    assert!(found.first().is_some_and(|fault| fault.starts_with("the repository's files cannot be listed: ")));
    assert!(found.get(1).is_some_and(|fault| fault.starts_with("git cannot list the repository's files: ")));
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
    put(
        root,
        ".config/nextest.toml",
        "not = [
",
    )?;
    assert_eq!(configs::runner(root).len(), 1);
    assert_eq!(configs::runner(&root.join("absent")), Vec::<String>::new());
    Ok(())
}
