use tempfile::tempdir;
use xtask::expectations::{self, MALFORMED, MOVED, PROVEN, UNSIGNED};

use crate::{Tested, failure, put, source};

const TESTS: &str =
    "#[test]\nfn holds() { assert_eq!(1, 1); }\n#[test]\nfn also() { assert_eq!(2, 2); }\nfn helper() {}\n";

#[test]
fn a_signed_test_or_golden_file_that_changes_or_goes_away_is_named_and_new_ones_are_free() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "crates/one/tests/golden/tools.json", "[]")?;
    put(root, "crates/one/tests/golden/tools.json.new", "[1]")?;
    put(root, "crates/notes/readme.md", "no tests")?;
    put(root, "crates/loose.txt", "a file")?;
    let signed = [source("crates/one/tests/suite/main.rs", TESTS), source("crates/one/src/lib.rs", "fn f() {}")];
    let trees = xtask::syntax::parse(&signed);
    assert_eq!(expectations::faults(root, &trees.parsed)?, [format!("crates/one {UNSIGNED}")]);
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
fn a_file_where_the_golden_or_the_crates_folder_should_be_holds_nothing_and_what_was_signed_is_missed() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    let none = xtask::syntax::parse(&[]);
    put(root, "crates/one/tests/golden/shape.txt", "a")?;
    assert_eq!(expectations::sign(root, &none.parsed)?, 1);
    let missed = [format!("crates/one: golden/shape.txt: {MOVED}")];
    for gone in ["crates/one/tests/golden", "crates"] {
        std::fs::remove_dir_all(root.join(gone))?;
        put(root, gone, "a file where the folder should be")?;
        assert_eq!(expectations::faults(root, &none.parsed)?, missed);
        assert_eq!(expectations::current(root, &none.parsed)?.len(), 0);
    }
    Ok(())
}

#[test]
fn a_golden_file_or_a_record_that_cannot_be_read_is_an_error_and_none_that_is_missing() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    let none = xtask::syntax::parse(&[]);
    put(root, "crates/one/tests/golden/shape.txt", "a")?;
    expectations::sign(root, &none.parsed)?;
    for path in ["crates/one/tests/golden/shape.txt", "proof/expectations/one.txt"] {
        let file = root.join(path);
        let kept = std::fs::read(&file)?;
        let locked = crate::unreadable(&file)?;
        let why = failure(std::fs::read(&file));
        assert_ne!(why, "");
        assert_eq!(failure(expectations::faults(root, &none.parsed)), format!("{path}: {why}"), "{path}");
        drop(locked);
        std::fs::remove_file(&file)?;
        std::fs::write(&file, kept)?;
    }
    assert_eq!(expectations::faults(root, &none.parsed)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_record_that_cannot_be_written_is_an_error() -> Tested {
    let folder = tempdir()?;
    put(folder.path(), "proof", "a file where the folder should be")?;
    let why = failure(std::fs::create_dir_all(folder.path().join("proof/expectations")));
    assert_ne!(why, "");
    assert_eq!(failure(expectations::sign(folder.path(), &xtask::syntax::parse(&[]).parsed)), why);
    Ok(())
}

#[test]
fn helpers_fakes_conditions_modules_golden_folders_and_vanished_tests_are_all_held() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "crates/one/tests/golden/inner/shape.txt", "a")?;
    let tests = "mod reads {\n    #[test]\n    fn works() { assert_eq!(1, 1); }\n}\nmod writes {\n    #[test]\n    fn works() { assert_eq!(2, 2); }\n}\nfn assert_kept(value: u8) { assert_eq!(value, 1); }\n";
    let kit = "pub fn fake() -> u8 { 1 }";
    let first = [source("crates/one/tests/suite/main.rs", tests), source("crates/testkit/src/fake.rs", kit)];
    let trees = xtask::syntax::parse(&first);
    assert_eq!(expectations::sign(root, &trees.parsed)?, 7);
    let signed = std::fs::read_to_string(root.join("proof/expectations/one.txt"))?;
    let keys: Vec<&str> = signed.lines().filter_map(|line| line.split_once(' ').map(|(_, key)| key)).collect();
    assert_eq!(
        keys,
        [
            "golden/inner/shape.txt",
            "tests/suite/main.rs::assert_kept",
            "tests/suite/main.rs::mod reads",
            "tests/suite/main.rs::mod writes",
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
    let vanished = expectations::faults(root, &xtask::syntax::parse(&[]).parsed)?;
    assert_eq!(vanished.len(), 7);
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

const ITEMS: &str = "const WANTED: [u8; 2] = [1, 2];
static SAID: &str = \"one two\";
type Shown = Vec<u8>;
#[derive(Debug, PartialEq)]
struct Held {
    one: u8,
}
enum Kind {
    One,
}
union Either {
    one: u8,
}
trait Told {
    fn told(&self) -> u8;
}
impl Told for Held {
    fn told(&self) -> u8 {
        1
    }
}
impl Held {
    const LEAST: u8 = 1;
}
mod inner {
    const WANTED: u8 = 3;
}
mod hostile;
";

fn moved_after(before: &str, after: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let folder = tempdir()?;
    let first = [source("crates/one/tests/suite/main.rs", before)];
    expectations::sign(folder.path(), &xtask::syntax::parse(&first).parsed)?;
    let then = [source("crates/one/tests/suite/main.rs", after)];
    let found = expectations::faults(folder.path(), &xtask::syntax::parse(&then).parsed)?;
    let key =
        |said: &String| Some(said.strip_suffix(MOVED)?.strip_prefix("crates/one: tests/suite/main.rs::")?.to_owned());
    Ok(found.iter().map(|said| key(said).unwrap_or_else(|| said.clone())).collect())
}

#[test]
fn a_table_a_type_a_module_or_the_head_of_an_implementation_is_signed_like_a_test() -> Tested {
    let cases = [
        ("[1, 2]", "[1, 3]", "const WANTED: "),
        ("one two", "onetwo", "static SAID: "),
        ("Vec<u8>", "Vec<u16>", "type Shown: "),
        ("Debug, PartialEq", "Debug", "struct Held: "),
        ("    One,", "    Two,", "enum Kind: "),
        ("union Either {\n    one: u8", "union Either {\n    one: i8", "union Either: "),
        ("fn told(&self) -> u8;", "fn told(&self) -> u16;", "trait Told: "),
        ("LEAST: u8 = 1", "LEAST: u8 = 2", "impl Held: "),
        ("impl Told for Held {", "impl<T> Told for Held {", "impl Told for Held: "),
        ("impl Told for Held {", "#[cfg(unix)]\nimpl Told for Held {", "impl Told for Held: "),
        ("impl Told for Held {", "impl Told for Held where u8: Copy {", "impl Told for Held: "),
        ("u8 = 3", "u8 = 4", "inner::const WANTED: "),
        ("mod inner {", "#[cfg(unix)]\nmod inner {", "mod inner: "),
        ("mod hostile;", "", "mod hostile: "),
        ("mod hostile;", "mod hostile {}", "mod hostile: "),
        ("mod hostile;", "#[cfg(unix)]\nmod hostile;", "mod hostile: "),
    ];
    for (was, now, key) in cases {
        assert_eq!(moved_after(ITEMS, &ITEMS.replacen(was, now, 1))?, [key], "{now}");
    }
    let spread = ITEMS.replace("{ one: u8 }", "{\n    one: u8\n}").replace("mod inner {", "mod inner\n{");
    assert_eq!(moved_after(ITEMS, &format!("{spread}const FRESH: u8 = 5;\nmod fresh;\n"))?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_condition_on_a_whole_file_of_tests_moves_all_it_holds_and_twins_are_signed_apart() -> Tested {
    let twins = "#[cfg(unix)]\nconst ROW: u8 = 1;\n#[cfg(windows)]\nconst ROW: u8 = 2;\nfn helper() {}\n";
    assert_eq!(moved_after(twins, &twins.replace("u8 = 2", "u8 = 3"))?, ["const ROW#2: "]);
    let whole = moved_after(twins, &format!("#![cfg(unix)]\n{twins}"))?;
    assert_eq!(whole, ["const ROW: ", "const ROW#2: ", "helper: "]);
    Ok(())
}

#[test]
fn a_line_of_the_record_that_names_nothing_is_a_fault_and_the_proof_a_changed_test_gave_is_counted() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let tests = [source("crates/one/tests/suite/main.rs", "fn helper() {}\n")];
    let trees = xtask::syntax::parse(&tests);
    expectations::sign(root, &trees.parsed)?;
    let sound = std::fs::read_to_string(root.join("proof/expectations/one.txt"))?;
    put(
        root,
        "proof/ledger/one.txt",
        "aa bb src/a.rs one\n~aa bb src/a.rs two\n- bb src/a.rs three\ncc - src/a.rs four\n",
    )?;
    assert_eq!(expectations::faults(root, &trees.parsed)?, Vec::<String>::new());
    put(root, "proof/expectations/one.txt", &format!("{sound}broken\n"))?;
    let proven = format!("crates/one: 2 {PROVEN}");
    let malformed = format!("proof/expectations/one.txt:2 {MALFORMED}");
    assert_eq!(expectations::faults(root, &trees.parsed)?, [malformed, proven]);
    Ok(())
}

#[test]
fn a_test_never_signed_is_named_at_the_landing_and_a_record_without_its_crate_goes_with_the_next_signing() -> Tested {
    use xtask::expectations::NEVER_SIGNED;
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "crates/one/tests/golden/shape.txt", "a\r\nb")?;
    let signed = [source("crates/one/tests/suite/main.rs", TESTS)];
    let trees = xtask::syntax::parse(&signed);
    assert_eq!(expectations::unsigned(root, &trees.parsed)?.len(), expectations::sign(root, &trees.parsed)?);
    assert_eq!(expectations::unsigned(root, &trees.parsed)?, Vec::<String>::new());
    let now =
        [source("crates/one/tests/suite/main.rs", &format!("{TESTS}#[test]\nfn fresh() {{ assert_eq!(3, 3); }}\n"))];
    let later = xtask::syntax::parse(&now);
    let fresh = format!("crates/one: tests/suite/main.rs::fresh: {NEVER_SIGNED}");
    assert_eq!(expectations::unsigned(root, &later.parsed)?, [fresh]);
    assert_eq!(expectations::faults(root, &later.parsed)?, Vec::<String>::new());
    put(root, "crates/one/tests/golden/shape.txt", "a\nb")?;
    assert_eq!(expectations::faults(root, &trees.parsed)?, [format!("crates/one: golden/shape.txt: {MOVED}")]);
    put(root, "crates/one/tests/golden/shape.txt", "a\r\nb")?;
    put(root, "proof/expectations/gone.txt", "0123 tests/suite/main.rs::old\n")?;
    assert_eq!(expectations::faults(root, &trees.parsed)?, [format!("crates/gone: tests/suite/main.rs::old: {MOVED}")]);
    expectations::sign(root, &trees.parsed)?;
    assert_eq!(expectations::faults(root, &trees.parsed)?, Vec::<String>::new());
    assert!(!root.join("proof/expectations/gone.txt").exists());
    Ok(())
}

#[test]
fn a_golden_file_that_the_tree_ignores_is_not_signed_so_that_a_fresh_checkout_misses_nothing() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    let golden = "crates/one/tests/golden";
    put(root, &format!("{golden}/shape.txt"), "a")?;
    put(root, &format!("{golden}/gone.txt"), "b")?;
    crate::snapshot(root)?;
    put(root, &format!("{golden}/.gitignore"), "*.orig\n")?;
    put(root, &format!("{golden}/shape.txt.orig"), "left by an editor")?;
    put(root, &format!("{golden}/fresh.txt"), "not tracked yet")?;
    let none = xtask::syntax::parse(&[]);
    assert_eq!(expectations::sign(root, &none.parsed)?, 4);
    let signed = std::fs::read_to_string(root.join("proof/expectations/one.txt"))?;
    let keys: Vec<&str> = signed.lines().filter_map(|line| line.split_once(' ').map(|(_, key)| key)).collect();
    assert_eq!(keys, ["golden/.gitignore", "golden/fresh.txt", "golden/gone.txt", "golden/shape.txt"]);
    std::fs::remove_file(root.join(golden).join("shape.txt.orig"))?;
    assert_eq!(expectations::faults(root, &none.parsed)?, Vec::<String>::new());
    std::fs::remove_file(root.join(golden).join("gone.txt"))?;
    assert_eq!(expectations::faults(root, &none.parsed)?, [format!("crates/one: golden/gone.txt: {MOVED}")]);
    Ok(())
}
