use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use tempfile::tempdir;
use xtask::seal;

use crate::{Tested, failure, put};

const ADVICE: &str = "only the reviewer changes the gate, and seals it with `cargo xtask seal`";

pub(crate) fn gate_files(root: &Path) -> std::io::Result<()> {
    put(root, "xtask/src/lib.rs", "fn a() {}\n")?;
    put(root, "Cargo.toml", "")?;
    put(root, "AGENTS.md", "a")?;
    put(root, "crates/one/src/lib.rs", "outside the seal")
}

#[test]
fn the_hash_is_the_first_half_of_blake3_and_ignores_carriage_returns() {
    assert_eq!(seal::hashed(b""), "af1349b9f5f9a1a6a0404dea36dcc949");
    assert_eq!(seal::hashed(b"abc"), "6437b3ac38465133ffb63b75273a8db5");
    assert_eq!(seal::hashed(b"one\r\ntwo\r\n"), seal::hashed(b"one\ntwo\n"));
    assert_eq!(seal::hashed(b"\r"), seal::hashed(b""));
    assert_eq!(seal::SEAL, "proof/seal");
}

#[test]
fn the_gates_own_files_are_the_tool_the_hooks_the_configurations_the_rules_and_the_audits() {
    let sealed = [
        "xtask",
        "hooks",
        ".claude",
        ".cargo",
        ".config",
        "Cargo.toml",
        "clippy.toml",
        "deny.toml",
        "rustfmt.toml",
        "rust-toolchain.toml",
        ".gitignore",
        ".gitleaks.toml",
        ".gitattributes",
        "AGENTS.md",
        "supply-chain",
    ];
    assert_eq!(seal::SEALED, sealed);
}

#[test]
fn sealing_lists_every_sealed_file_with_its_hash_and_leaves_the_others_out() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    gate_files(folder.path())?;
    seal::seal(folder.path())?;
    let written = fs::read_to_string(folder.path().join(seal::SEAL))?;
    assert_eq!(
        written,
        format!(
            "{} AGENTS.md\n{} Cargo.toml\n{} xtask/src/lib.rs\n",
            seal::hashed(b"a"),
            seal::hashed(b""),
            seal::hashed(b"fn a() {}\n")
        )
    );
    assert_eq!(seal::faults(folder.path()), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_sealed_file_that_changed_was_added_or_is_gone_is_named() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    gate_files(folder.path())?;
    seal::seal(folder.path())?;
    put(folder.path(), "AGENTS.md", "b")?;
    put(folder.path(), ".cargo/config.toml", "new")?;
    fs::remove_file(folder.path().join("Cargo.toml"))?;
    put(folder.path(), "crates/one/src/lib.rs", "changed but not sealed")?;
    assert_eq!(
        seal::faults(folder.path()),
        [
            format!(".cargo/config.toml differs from what was sealed: {ADVICE}"),
            format!("AGENTS.md differs from what was sealed: {ADVICE}"),
            format!("Cargo.toml was sealed and is gone: {ADVICE}"),
        ]
    );
    Ok(())
}

#[test]
fn the_app_s_own_lock_is_no_file_of_the_gate_and_another_file_beside_it_is() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    gate_files(folder.path())?;
    put(folder.path(), ".gitignore", &fs::read_to_string(crate::real_root().join(".gitignore"))?)?;
    seal::seal(folder.path())?;
    put(folder.path(), ".claude/scheduled_tasks.lock", "held")?;
    assert_eq!(seal::faults(folder.path()), Vec::<String>::new());
    put(folder.path(), ".claude/settings.json", "{}")?;
    assert_eq!(seal::faults(folder.path()), [format!(".claude/settings.json differs from what was sealed: {ADVICE}")]);
    Ok(())
}

#[test]
fn line_endings_and_a_seal_written_with_them_change_nothing() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    gate_files(folder.path())?;
    seal::seal(folder.path())?;
    put(folder.path(), "xtask/src/lib.rs", "fn a() {}\r\n")?;
    let written = fs::read_to_string(folder.path().join(seal::SEAL))?;
    fs::write(folder.path().join(seal::SEAL), written.replace('\n', "\r\n"))?;
    assert_eq!(seal::faults(folder.path()), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_missing_or_malformed_seal_leaves_every_file_unsealed() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    gate_files(folder.path())?;
    let all = [
        format!("AGENTS.md differs from what was sealed: {ADVICE}"),
        format!("Cargo.toml differs from what was sealed: {ADVICE}"),
        format!("xtask/src/lib.rs differs from what was sealed: {ADVICE}"),
    ];
    assert_eq!(seal::faults(folder.path()), all);
    put(folder.path(), seal::SEAL, "garbage\n")?;
    assert_eq!(seal::faults(folder.path()), all);
    let nowhere = seal::faults(&folder.path().join("nowhere"));
    assert_eq!(nowhere.len(), 1);
    assert!(nowhere.first().is_some_and(|fault| fault.starts_with("the gate's files cannot be read: ")));
    Ok(())
}

#[test]
fn a_seal_that_cannot_be_written_is_an_error() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    put(folder.path(), "proof", "a file where the folder should be")?;
    assert_eq!(seal::seal(folder.path()).map_err(|error| error.kind()), Err(ErrorKind::AlreadyExists));
    Ok(())
}

#[test]
fn a_gate_file_that_cannot_be_read_is_named() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    gate_files(folder.path())?;
    let file = folder.path().join("AGENTS.md");
    let lock = crate::unreadable(&file)?;
    let why = failure(fs::read(&file));
    assert_eq!(seal::faults(folder.path()), [format!("the gate's files cannot be read: {why}")]);
    assert!(!xtask::stamp::stamped(folder.path(), &crate::judge()));
    assert_eq!(lock.held(), cfg!(windows));
    Ok(())
}

#[test]
fn a_new_file_in_a_sealed_folder_is_sealed_whether_or_not_git_tracks_it_but_an_ignored_one_is_not() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    gate_files(root)?;
    put(root, ".gitignore", "*.local.json\n")?;
    seal::seal(root)?;
    put(root, ".claude/settings.local.json", "kept on this machine")?;
    assert_eq!(seal::faults(root), Vec::<String>::new());
    put(root, ".gitignore", "*.local.json\n/docs/\n")?;
    assert_eq!(seal::faults(root), [format!(".gitignore differs from what was sealed: {ADVICE}")]);
    put(root, ".gitignore", "*.local.json\n")?;
    put(root, "xtask/src/new.rs", "fn added() {}")?;
    assert_eq!(seal::faults(root), [format!("xtask/src/new.rs differs from what was sealed: {ADVICE}")]);
    Ok(())
}

#[test]
fn a_tracked_gate_file_deleted_from_the_tree_is_gone_and_a_line_that_holds_no_hash_is_ignored() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    gate_files(root)?;
    assert!(crate::git(root).args(["add", "--all"]).status()?.success());
    seal::seal(root)?;
    let mut sealed = fs::read_to_string(root.join(seal::SEAL))?;
    sealed.push_str("cafe xtask/src/gone.rs\n");
    fs::write(root.join(seal::SEAL), sealed)?;
    assert_eq!(seal::faults(root), Vec::<String>::new());
    fs::remove_file(root.join("AGENTS.md"))?;
    assert_eq!(seal::faults(root), [format!("AGENTS.md was sealed and is gone: {ADVICE}")]);
    Ok(())
}

#[test]
fn a_file_that_cannot_be_replaced_keeps_what_it_held() -> Tested {
    let folder = tempdir()?;
    let file = folder.path().join("proof/kept.txt");
    xtask::files::replace(&file, b"before")?;
    let blocking = folder.path().join("proof/kept.txt.writing");
    fs::create_dir_all(&blocking)?;
    assert_eq!(failure(xtask::files::replace(&file, b"after")), failure(fs::File::create(&blocking)));
    assert_eq!(fs::read(&file)?, b"before");
    fs::remove_dir(&blocking)?;
    xtask::files::replace(&file, b"")?;
    assert_eq!(fs::read(&file)?, b"");
    Ok(())
}

#[test]
fn a_file_whose_place_is_taken_is_not_written_and_leaves_nothing_beside_it() -> Tested {
    let folder = tempdir()?;
    let taken = folder.path().join("taken.txt");
    fs::create_dir_all(taken.join("held"))?;
    let another = folder.path().join("another.txt");
    fs::write(&another, "after")?;
    let why = failure(fs::rename(&another, &taken));
    assert_eq!(failure(xtask::files::replace(&taken, b"after")), why);
    assert_ne!(why, "");
    assert!(!folder.path().join("taken.txt.writing").exists());
    Ok(())
}
