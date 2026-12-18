use tempfile::tempdir;
use xtask::expectations::{self, MOVED};

use crate::{Tested, failure, put, source};

const TESTS: &str =
    "#[test]\nfn holds() { assert_eq!(1, 1); }\n#[test]\nfn also() { assert_eq!(2, 2); }\nfn helper() {}\n";

#[test]
fn a_signed_test_or_golden_file_that_changes_or_goes_away_is_named_and_new_ones_are_free() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "crates/one/tests/golden/tools.json", "[]")?;
    put(root, "crates/one/tests/golden/tools.json.new", "[1]")?;
    put(root, "crates/notes/readme.md", "no tests")?;
    put(root, "crates/loose.txt", "a file")?;
    let signed = [source("crates/one/tests/suite/main.rs", TESTS), source("crates/one/src/lib.rs", "fn f() {}")];
    let trees = xtask::syntax::parse(&signed);
    assert_eq!(expectations::faults(root, &trees.parsed)?, Vec::<String>::new());
    assert_eq!(expectations::sign(root, &trees.parsed)?, 3);
    assert_eq!(expectations::faults(root, &trees.parsed)?, Vec::<String>::new());
    let changed = TESTS.replace("assert_eq!(1, 1)", "assert_eq!(1, 2)").replace("fn also", "fn renamed");
    let now =
        [source("crates/one/tests/suite/main.rs", &format!("{changed}#[test]\nfn fresh() {{ assert_eq!(3, 3); }}\n"))];
    put(root, "crates/one/tests/golden/tools.json", "[2]")?;
    let later = xtask::syntax::parse(&now);
    let moved = |key: &str| format!("crates/one: {key}: {MOVED}");
    let expected =
        [moved("golden/tools.json"), moved("tests/suite/main.rs::also"), moved("tests/suite/main.rs::holds")];
    assert_eq!(expectations::faults(root, &later.parsed)?, expected);
    Ok(())
}

#[test]
fn a_ledger_or_golden_folder_that_cannot_be_read_or_written_is_an_error() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "crates/one/tests/golden", "a file where the folder should be")?;
    let none = xtask::syntax::parse(&[]);
    assert_eq!(expectations::faults(root, &none.parsed)?, Vec::<String>::new());
    let other = tempdir()?;
    put(other.path(), "crates", "a file where the folder should be")?;
    assert_eq!(expectations::sign(other.path(), &none.parsed)?, 0);
    let blocked = tempdir()?;
    put(blocked.path(), "proof", "a file where the folder should be")?;
    let why = failure(std::fs::create_dir_all(blocked.path().join("proof/expectations")));
    assert_eq!(failure(expectations::sign(blocked.path(), &none.parsed)), why);
    Ok(())
}
