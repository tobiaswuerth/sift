use std::fs;
use std::path::Path;

use tempfile::tempdir;

use crate::proof::{hash_of, ledger, project};
use crate::running::ran;
use crate::{Tested, fail, failure, pass, put, repository, snapshot};

const LEDGER: &str = "proof/ledger/one.txt";
const LOST: &str = "crates/one had a ledger, as git's history or proof/attacks.txt shows, and adopted anew it would \
                    count what it owes as inherited: restore proof/ledger/one.txt from the last commit that holds it, \
                    the first that `git log --all --full-history --diff-filter=d -- proof/ledger/one.txt` names";
const UNADOPTED: &str = "crates/one has no ledger: where it had one, the reviewer restores its file under \
                         proof/ledger/ from git, and where it is new, adopts it with `cargo xtask adopt PACKAGE`";
const ADOPTED: &str = "crates/one: 1 functions adopted as inherited";

fn tree(root: &Path) -> Tested {
    project(root, "fn alpha() {}\n")?;
    snapshot(root)?;
    crate::aged(&root.join("xtask/src/lib.rs"))?;
    Ok(())
}

fn did(root: &Path, words: &[&str]) -> Tested {
    let output =
        crate::git(root).args(["-c", "user.name=Ada", "-c", "user.email=ada@example.org"]).args(words).output()?;
    if output.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&output.stderr).into()) }
}

fn assert_refused(root: &Path) {
    assert_eq!(ran(&["adopt", "crates/one"], root, &[]), fail(&[LOST]));
    assert_eq!(ran(&["debt"], root, &[]), pass(&[UNADOPTED]));
    assert!(!root.join(LEDGER).exists());
}

#[test]
fn a_ledger_that_was_deleted_is_to_be_restored_and_not_adopted_anew() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    tree(root)?;
    put(root, LEDGER, "- - src/lib.rs alpha\n")?;
    snapshot(root)?;
    fs::remove_file(root.join(LEDGER))?;
    assert_refused(root);
    snapshot(root)?;
    assert_refused(root);
    Ok(())
}

#[test]
fn a_ledger_that_a_merge_dropped_is_to_be_restored_and_not_adopted_anew() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    tree(root)?;
    did(root, &["branch", "-M", "whole"])?;
    did(root, &["checkout", "-q", "-b", "side"])?;
    put(root, LEDGER, "- - src/lib.rs alpha\n")?;
    snapshot(root)?;
    did(root, &["checkout", "-q", "whole"])?;
    put(root, "notes.md", "beside")?;
    snapshot(root)?;
    did(root, &["merge", "-q", "--no-commit", "--no-ff", "side"])?;
    fs::remove_file(root.join(LEDGER))?;
    snapshot(root)?;
    did(root, &["branch", "-q", "-D", "side"])?;
    assert_refused(root);
    Ok(())
}

#[test]
fn a_package_that_the_log_of_attests_names_is_not_adopted_anew_and_one_of_a_longer_name_is_another() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    tree(root)?;
    put(root, "proof/attacks.txt", "crates/one: 1 functions, attacked by a model at 0000\n")?;
    assert_refused(root);
    put(root, "proof/attacks.txt", "crates/one-more: 1 functions, attacked by crates/one: at 0000\n")?;
    assert_eq!(ran(&["adopt", "crates/one"], root, &[]), pass(&[ADOPTED]));
    Ok(())
}

#[test]
fn a_new_crate_is_adopted_beside_the_ledgers_of_others_and_its_folder_may_end_in_a_slash() -> Tested {
    let alpha = hash_of("fnalpha(){}");
    for named in ["crates/one", "crates/one/"] {
        let folder = tempdir()?;
        let root = folder.path();
        put(root, "proof/ledger/two.txt", "- - src/lib.rs beta\n")?;
        put(root, "proof/attacks.txt", "crates/two: 1 functions, attacked by a model at 0000\n")?;
        tree(root)?;
        assert_eq!(ran(&["adopt", named], root, &[]), pass(&[ADOPTED]), "{named}");
        assert_eq!(ledger(root)?, format!("~{alpha} ~{alpha} src/lib.rs alpha\n"));
    }
    Ok(())
}

#[test]
fn a_package_is_not_adopted_where_its_history_cannot_be_read() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "crates/one/src/lib.rs", "fn alpha() {}\n")?;
    put(root, "xtask/src/lib.rs", "")?;
    let unread = |why: String| fail(&[format!("the history of the ledger cannot be read: {why}").as_str()]);
    let adopting = || crate::heard(|say| xtask::proof::adopt(root, "crates/one", say));
    let words = ["log", "--all", "--full-history", "--max-count=1", "--format=%H", "--", LEDGER];
    let why = failure(xtask::files::git(root, &words));
    assert_ne!(why, "");
    assert_eq!(adopting(), unread(why));
    repository(root)?;
    fs::create_dir_all(root.join("proof"))?;
    fs::write(root.join("proof/attacks.txt"), [0xff_u8])?;
    let garbled = failure(fs::read_to_string(root.join("proof/attacks.txt")));
    assert_eq!(adopting(), unread(format!("proof/attacks.txt: {garbled}")));
    assert!(!root.join(LEDGER).exists());
    Ok(())
}
