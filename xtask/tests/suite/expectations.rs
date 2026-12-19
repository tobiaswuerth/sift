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
    assert_eq!(expectations::sign(root, &trees.parsed)?, 4);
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

#[test]
fn helpers_fakes_conditions_modules_golden_folders_and_vanished_tests_are_all_held() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "crates/one/tests/golden/inner/shape.txt", "a")?;
    let tests = "mod reads {\n    #[test]\n    fn works() { assert_eq!(1, 1); }\n}\nmod writes {\n    #[test]\n    fn works() { assert_eq!(2, 2); }\n}\nfn assert_kept(value: u8) { assert_eq!(value, 1); }\n";
    let kit = "pub fn fake() -> u8 { 1 }";
    let first = [source("crates/one/tests/suite/main.rs", tests), source("crates/testkit/src/fake.rs", kit)];
    let trees = xtask::syntax::parse(&first);
    assert_eq!(expectations::sign(root, &trees.parsed)?, 5);
    let signed = std::fs::read_to_string(root.join("proof/expectations/one.txt"))?;
    let keys: Vec<&str> = signed.lines().filter_map(|line| line.split_once(' ').map(|(_, key)| key)).collect();
    assert_eq!(
        keys,
        [
            "golden/inner/shape.txt",
            "tests/suite/main.rs::assert_kept",
            "tests/suite/main.rs::reads::works",
            "tests/suite/main.rs::writes::works"
        ]
    );
    let weakened = tests
        .replacen("assert_eq!(1, 1)", "assert_eq!(1, 1.min(1))", 1)
        .replace("assert_eq!(value, 1)", "assert_eq!(value, value)")
        .replacen(
            "    #[test]\n    fn works() { assert_eq!(2",
            "    #[cfg(windows)]\n    #[cfg(unix)]\n    #[test]\n    fn works() { assert_eq!(2",
            1,
        );
    let later = [
        source("crates/one/tests/suite/main.rs", &weakened),
        source("crates/testkit/src/fake.rs", "pub fn fake() -> u8 { 2 }"),
    ];
    let changed = xtask::syntax::parse(&later);
    let moved = |package: &str, key: &str| format!("{package}: {key}: {MOVED}");
    assert_eq!(
        expectations::faults(root, &changed.parsed)?,
        [
            moved("crates/one", "tests/suite/main.rs::assert_kept"),
            moved("crates/one", "tests/suite/main.rs::reads::works"),
            moved("crates/one", "tests/suite/main.rs::writes::works"),
            moved("crates/testkit", "src/fake.rs::fake"),
        ]
    );
    std::fs::remove_dir_all(root.join("crates/one/tests"))?;
    let none = xtask::syntax::parse(&[]);
    let vanished = expectations::faults(root, &none.parsed)?;
    assert_eq!(vanished.len(), 5);
    assert_eq!(vanished.first(), Some(&moved("crates/one", "golden/inner/shape.txt")));
    Ok(())
}

#[test]
fn functions_of_one_name_in_one_file_are_signed_apart() -> Tested {
    let folder = tempdir()?;
    let tests = "#[cfg(windows)]\n#[test]\nfn works() { assert_eq!(1, 1); }\n#[cfg(unix)]\n#[test]\nfn works() { assert_eq!(2, 2); }\n";
    let signed = [source("crates/one/tests/suite/main.rs", tests)];
    let first = xtask::syntax::parse(&signed);
    assert_eq!(expectations::sign(folder.path(), &first.parsed)?, 2);
    let changed = tests.replacen("assert_eq!(1, 1)", "assert_eq!(1, 3)", 1);
    let edited = [source("crates/one/tests/suite/main.rs", &changed)];
    let later = xtask::syntax::parse(&edited);
    let moved = format!("crates/one: tests/suite/main.rs::works: {MOVED}");
    assert_eq!(expectations::faults(folder.path(), &later.parsed)?, [moved]);
    Ok(())
}
