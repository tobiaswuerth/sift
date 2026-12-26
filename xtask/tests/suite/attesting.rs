use std::fs;
use std::path::Path;

use tempfile::tempdir;

use crate::proof::{adopted, hash_of, ledger};
use crate::running::ran;
use crate::{Heard, Tested, fail, failure, pass, put, snapshot};

const ATTACKS: &str = "proof/attacks.txt";
const EARLIER: &str = "crates/one: 1 functions, attacked by an earlier model at 0000\n";
const CONTROLLED: &str = "the name of who attacked holds a line end, a tab or another control character: write it as \
                          plain text on one line";

fn tree(root: &Path) -> Tested {
    adopted(root, "fn alpha() {}\n")?;
    put(root, ATTACKS, EARLIER)?;
    crate::aged(&root.join("xtask/src/lib.rs"))?;
    Ok(snapshot(root)?)
}

fn attest(root: &Path, by: &str) -> Heard {
    ran(&["attest", "crates/one", by, "HEAD"], root, &[])
}

#[test]
fn an_attest_over_a_ledger_that_cannot_be_read_names_its_line_and_leaves_the_log_as_it_was() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    tree(root)?;
    let merged = format!("{}<<<<<<< HEAD\n", ledger(root)?);
    put(root, "proof/ledger/one.txt", &merged)?;
    let said = "the ledger cannot be read: proof/ledger/one.txt:2 holds no mutation mark, attack mark and function: \
                restore the file from git";
    assert_eq!(attest(root, "a model"), fail(&[said]));
    assert_eq!(fs::read_to_string(root.join(ATTACKS))?, EARLIER);
    assert_eq!(ledger(root)?, merged);
    Ok(())
}

#[test]
fn an_attest_whose_ledger_cannot_be_written_leaves_the_log_as_it_was() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    tree(root)?;
    let before = ledger(root)?;
    let blocking = root.join("proof/ledger/one.txt.writing");
    fs::create_dir(&blocking)?;
    let why = failure(fs::write(&blocking, ""));
    assert_eq!(attest(root, "a model"), fail(&[format!("the ledger cannot be written: {why}").as_str()]));
    assert_eq!(fs::read_to_string(root.join(ATTACKS))?, EARLIER);
    assert_eq!(ledger(root)?, before);
    Ok(())
}

#[test]
fn an_attest_holds_beside_a_broken_ledger_of_another_package_and_leaves_that_one_alone() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "crates/two/src/lib.rs", "fn beta() {}\n")?;
    put(root, "proof/ledger/two.txt", "<<<<<<< HEAD\n")?;
    tree(root)?;
    assert_eq!(attest(root, "a model"), pass(&[]));
    let alpha = hash_of("fnalpha(){}");
    assert_eq!(ledger(root)?, format!("~{alpha} {alpha} src/lib.rs alpha\n"));
    assert_eq!(fs::read_to_string(root.join(ATTACKS))?.lines().count(), 2);
    assert_eq!(fs::read_to_string(root.join("proof/ledger/two.txt"))?, "<<<<<<< HEAD\n");
    Ok(())
}

#[test]
fn a_name_with_a_control_character_is_refused_and_one_of_plain_text_is_logged() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    tree(root)?;
    let before = ledger(root)?;
    for by in ["mallory\ncrates/two: 9 functions, attacked by a panel at 0000", "a\tmodel", "a model\r"] {
        assert_eq!(attest(root, by), fail(&[CONTROLLED]), "{by}");
    }
    assert_eq!(fs::read_to_string(root.join(ATTACKS))?, EARLIER);
    assert_eq!(ledger(root)?, before);
    assert_eq!(attest(root, "Jörg Ä. Beispiel 2.0"), pass(&[]));
    let log = fs::read_to_string(root.join(ATTACKS))?;
    let added = log.strip_prefix(EARLIER).and_then(|added| added.split_once(" at "));
    assert_eq!(added.map(|(said, _)| said), Some("crates/one: 1 functions, attacked by Jörg Ä. Beispiel 2.0"));
    Ok(())
}

#[test]
fn a_package_that_owes_no_proof_is_told_so_and_nothing_is_recorded_for_it() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "crates/testkit/src/lib.rs", "pub fn fake() {}\n")?;
    tree(root)?;
    let said = "crates/testkit holds what the tests share: its functions owe neither mutants nor an attack, so \
                nothing is recorded for it";
    assert_eq!(ran(&["attest", "crates/testkit", "a model", "HEAD"], root, &[]), fail(&[said]));
    assert_eq!(ran(&["adopt", "crates/testkit"], root, &[]), fail(&[said]));
    assert_eq!(fs::read_to_string(root.join(ATTACKS))?, EARLIER);
    assert!(!root.join("proof/ledger/testkit.txt").exists());
    Ok(())
}
