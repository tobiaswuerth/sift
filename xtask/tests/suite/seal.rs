use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use tempfile::tempdir;
use xtask::seal;

use crate::{Tested, failure, put};

const ADVICE: &str = "only the reviewer changes the gate, and seals it with `cargo xtask seal`";

fn gate_files(root: &Path) -> std::io::Result<()> {
    put(root, "xtask/src/lib.rs", "fn a() {}\n")?;
    put(root, "Cargo.toml", "")?;
    put(root, "AGENTS.md", "a")?;
    put(root, "crates/one/src/lib.rs", "outside the seal")
}

#[test]
fn the_hash_is_fnv_one_a_that_ignores_carriage_returns() {
    assert_eq!(format!("{:016x}", seal::hashed(b"")), "cbf29ce484222325");
    assert_eq!(format!("{:016x}", seal::hashed(b"a")), "af63dc4c8601ec8c");
    assert_eq!(format!("{:016x}", seal::hashed(b"foobar")), "85944171f73967e8");
    assert_eq!(seal::hashed(b"one\r\ntwo\r\n"), seal::hashed(b"one\ntwo\n"));
    assert_eq!(seal::hashed(b"\r"), seal::hashed(b""));
    assert_eq!(seal::SEAL, "proof/seal");
}

#[test]
fn sealing_lists_every_sealed_file_with_its_hash_and_leaves_the_others_out() -> Tested {
    let folder = tempdir()?;
    gate_files(folder.path())?;
    seal::seal(folder.path())?;
    let written = fs::read_to_string(folder.path().join(seal::SEAL))?;
    assert_eq!(
        written,
        format!(
            "{:016x} AGENTS.md\n{:016x} Cargo.toml\n{:016x} xtask/src/lib.rs\n",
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
fn line_endings_and_a_seal_written_with_them_change_nothing() -> Tested {
    let folder = tempdir()?;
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
    gate_files(folder.path())?;
    let all = [
        format!("AGENTS.md differs from what was sealed: {ADVICE}"),
        format!("Cargo.toml differs from what was sealed: {ADVICE}"),
        format!("xtask/src/lib.rs differs from what was sealed: {ADVICE}"),
    ];
    assert_eq!(seal::faults(folder.path()), all);
    put(folder.path(), seal::SEAL, "garbage\n")?;
    assert_eq!(seal::faults(folder.path()), all);
    assert_eq!(seal::faults(&folder.path().join("nowhere")), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_seal_that_cannot_be_written_is_an_error() -> Tested {
    let folder = tempdir()?;
    put(folder.path(), "proof", "a file where the folder should be")?;
    assert_eq!(seal::seal(folder.path()).map_err(|error| error.kind()), Err(ErrorKind::AlreadyExists));
    Ok(())
}

#[test]
fn a_tree_is_stamped_once_and_any_change_to_a_tracked_file_invalidates_the_stamp() -> Tested {
    let folder = tempdir()?;
    gate_files(folder.path())?;
    assert!(!seal::stamped(folder.path()));
    seal::stamp(folder.path())?;
    assert!(seal::stamped(folder.path()));
    for (path, text) in [
        ("xtask/src/lib.rs", "fn b() {}\n"),
        ("crates/one/src/lib.rs", "changed"),
        ("docs/new.md", "a new file"),
        ("proof/ledger/one.txt", "a line"),
        ("Cargo.lock", "lock"),
        ("README.md", "text"),
    ] {
        seal::stamp(folder.path())?;
        put(folder.path(), path, text)?;
        assert!(!seal::stamped(folder.path()), "{path}");
    }
    seal::stamp(folder.path())?;
    put(folder.path(), "target/other", "ignored")?;
    assert!(seal::stamped(folder.path()));
    fs::remove_file(folder.path().join("README.md"))?;
    assert!(!seal::stamped(folder.path()));
    Ok(())
}

#[cfg(windows)]
#[test]
fn a_gate_file_that_cannot_be_read_is_named() -> Tested {
    use std::os::windows::fs::OpenOptionsExt;
    let folder = tempdir()?;
    gate_files(folder.path())?;
    let file = folder.path().join("AGENTS.md");
    let held = fs::OpenOptions::new().read(true).share_mode(0).open(&file)?;
    let why = failure(fs::read(&file));
    assert_eq!(seal::faults(folder.path()), [format!("the gate's files cannot be read: {why}")]);
    assert!(!seal::stamped(folder.path()));
    drop(held);
    Ok(())
}

#[test]
fn a_stamp_that_cannot_be_written_is_an_error() -> Tested {
    let folder = tempdir()?;
    put(folder.path(), "target", "a file where the folder should be")?;
    assert_eq!(seal::stamp(folder.path()).map_err(|error| error.kind()), Err(ErrorKind::AlreadyExists));
    Ok(())
}
