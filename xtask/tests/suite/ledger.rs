use std::fs;
use std::path::Path;

use tempfile::tempdir;
use xtask::ledger::{self, ADOPTED, Column, Known};
use xtask::seal::hashed;
use xtask::sources::Source;
use xtask::syntax;

use crate::{Tested, failure, put, source};

fn hash_of(text: &str) -> String {
    hashed(text.as_bytes())
}

fn known_of(sources: &[Source]) -> Vec<Known> {
    let trees = syntax::parse(sources);
    ledger::known(&trees.parsed)
}

fn keys(known: &[Known]) -> Vec<&str> {
    known.iter().map(|one| one.key.as_str()).collect()
}

fn names(known: &[&Known]) -> Vec<String> {
    known.iter().map(|one| one.key.clone()).collect()
}

fn ledger_text(root: &Path, name: &str) -> std::io::Result<String> {
    fs::read_to_string(root.join(format!("proof/ledger/{name}.txt")))
}

#[test]
fn a_function_is_known_by_its_file_its_owner_and_the_hash_of_its_text_without_blanks() {
    let code = "pub fn run() {}\nstruct Held;\nimpl Held {\n    fn go(&self) {\n        let a = 1;\n    }\n}\ntrait Walk {\n    fn step(&self);\n}\n";
    let known = known_of(&[source("crates/one/src/lib.rs", code), source("xtask/src/main.rs", "fn main() {}")]);
    assert_eq!(keys(&known), ["src/lib.rs run", "src/lib.rs Held::go", "src/main.rs main"]);
    let shown: Vec<(&str, &str, &str, &str)> = known
        .iter()
        .map(|one| (one.package.as_str(), one.path.as_str(), one.name.as_str(), one.hash.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            ("crates/one", "crates/one/src/lib.rs", "run", hash_of("pubfnrun(){}").as_str()),
            ("crates/one", "crates/one/src/lib.rs", "go", hash_of("fngo(&self){leta=1;}").as_str()),
            ("xtask", "xtask/src/main.rs", "main", hash_of("fnmain(){}").as_str()),
        ]
    );
}

#[test]
fn tests_and_the_test_kit_are_not_known() {
    let code = "fn run() {}";
    let known = known_of(&[
        source("crates/one/tests/suite/main.rs", code),
        source("crates/testkit/src/lib.rs", code),
        source("crates/testkit-more/src/lib.rs", code),
    ]);
    assert_eq!(keys(&known), ["src/lib.rs run"]);
    assert_eq!(known.first().map(|one| one.package.as_str()), Some("crates/testkit-more"));
}

#[test]
fn two_functions_of_one_name_in_one_file_are_told_apart_by_their_module_or_else_by_a_number() {
    let code = "mod a {\n    fn same() {}\n}\nmod b {\n    fn same() {}\n}\nfn same() {}\nimpl Show for Held {\n    fn same() {}\n}\nimpl Tell for Held {\n    fn same() {}\n}\n";
    let known = known_of(&[source("crates/one/src/a.rs", code), source("crates/two/src/a.rs", "fn same() {}")]);
    assert_eq!(
        keys(&known),
        [
            "src/a.rs a::same",
            "src/a.rs b::same",
            "src/a.rs same",
            "src/a.rs Held::same",
            "src/a.rs Held::same#2",
            "src/a.rs same"
        ]
    );
    let hashes: Vec<&str> = known.iter().map(|one| one.hash.as_str()).collect();
    assert_eq!(hashes.iter().collect::<std::collections::BTreeSet<_>>().len(), 1);
}

#[test]
fn reformatting_keeps_the_hash_and_a_changed_body_changes_it() {
    let hash = |code: &str| known_of(&[source("crates/one/src/a.rs", code)]).first().map(|one| one.hash.clone());
    let plain = hash("fn run() { let a = 1; }");
    assert_eq!(plain, hash("fn  run()\n{\n\tlet a   =  1;\n}\n"));
    assert_eq!(plain, hash("\n\n// text\nfn run() { let a = 1; }"));
    assert_ne!(plain, hash("fn run() { let a = 2; }"));
}

#[test]
fn a_package_is_adopted_when_its_ledger_file_exists_and_a_malformed_line_is_refused() -> Tested {
    let folder = tempdir()?;
    assert!(!ledger::adopted(folder.path(), "crates/one"));
    assert_eq!(ledger::read(folder.path(), "crates/one")?.len(), 0);
    put(folder.path(), "proof/ledger/one.txt", "~aa ~bb src/a.rs Held::go\n- cc src/a.rs run#2\n")?;
    assert!(ledger::adopted(folder.path(), "crates/one"));
    let rows = ledger::read(folder.path(), "crates/one")?;
    let shown: Vec<(&str, &str, &str)> =
        rows.iter().map(|(key, row)| (key.as_str(), row.mutants.as_str(), row.attack.as_str())).collect();
    assert_eq!(shown, [("src/a.rs Held::go", "~aa", "~bb"), ("src/a.rs run#2", "-", "cc")]);
    put(folder.path(), "proof/ledger/one.txt", "~aa ~bb src/a.rs Held::go\ntwo words\n")?;
    let broken = ledger::read(folder.path(), "crates/one").map(|held| held.len()).map_err(|error| error.kind());
    assert_eq!(broken, Err(std::io::ErrorKind::InvalidData));
    Ok(())
}

#[test]
fn adopting_marks_every_function_as_inherited_and_happens_once() -> Tested {
    let folder = tempdir()?;
    let code = "fn one() {}\nfn two() {}\n";
    let known = known_of(&[source("crates/one/src/a.rs", code), source("crates/two/src/a.rs", "fn other() {}")]);
    assert_eq!(ledger::adopt(folder.path(), &known, "crates/one")?, 2);
    let one = hash_of("fnone(){}");
    let two = hash_of("fntwo(){}");
    let adopted = format!("~{one} ~{one} src/a.rs one\n~{two} ~{two} src/a.rs two\n");
    assert_eq!(ledger_text(folder.path(), "one")?, adopted);
    assert!(!ledger::adopted(folder.path(), "crates/two"));
    let grown =
        known_of(&[source("crates/one/src/a.rs", "fn one() { let changed = 1; }\nfn two() {}\nfn three() {}\n")]);
    for later in [&known, &grown] {
        let refused = ledger::adopt(folder.path(), later, "crates/one").map_err(|error| error.to_string());
        assert_eq!(refused, Err(format!("crates/one {ADOPTED}")));
        assert_eq!(ledger_text(folder.path(), "one")?, adopted);
    }
    assert_eq!(names(&ledger::owed(folder.path(), &grown, Column::Mutants)?), ["src/a.rs one", "src/a.rs three"]);
    Ok(())
}

#[test]
fn what_is_inherited_or_changed_since_is_owed_and_reformatting_is_not() -> Tested {
    let folder = tempdir()?;
    let known = known_of(&[source("crates/one/src/a.rs", "fn one() {}\nfn two() {}\n")]);
    assert_eq!(names(&ledger::owed(folder.path(), &known, Column::Mutants)?), ["src/a.rs one", "src/a.rs two"]);
    ledger::adopt(folder.path(), &known, "crates/one")?;
    assert_eq!(names(&ledger::owed(folder.path(), &known, Column::Mutants)?), Vec::<String>::new());
    assert_eq!(
        names(&ledger::inherited(folder.path(), &known, "crates/one", Column::Attack)?),
        ["src/a.rs one", "src/a.rs two"]
    );
    let edited = known_of(&[source("crates/one/src/a.rs", "fn  one()  {}\nfn two() { let x = 1; }\nfn added() {}\n")]);
    let owed = ledger::owed(folder.path(), &edited, Column::Attack)?;
    assert_eq!(names(&owed), ["src/a.rs two", "src/a.rs added"]);
    assert_eq!(names(&ledger::inherited(folder.path(), &edited, "crates/one", Column::Mutants)?), ["src/a.rs one"]);
    assert_eq!(
        names(&ledger::inherited(folder.path(), &edited, "crates/other", Column::Mutants)?),
        Vec::<String>::new()
    );
    Ok(())
}

#[test]
fn settling_marks_the_proven_column_drops_removed_functions_and_keeps_the_other_column() -> Tested {
    let folder = tempdir()?;
    let known = known_of(&[source("crates/one/src/a.rs", "fn one() {}\nfn two() {}\n")]);
    ledger::adopt(folder.path(), &known, "crates/one")?;
    let proven: Vec<&Known> = known.iter().filter(|one| one.name == "one").collect();
    ledger::settle(folder.path(), &known, &proven, Column::Mutants)?;
    let one = hash_of("fnone(){}");
    let two = hash_of("fntwo(){}");
    assert_eq!(ledger_text(folder.path(), "one")?, format!("{one} ~{one} src/a.rs one\n~{two} ~{two} src/a.rs two\n"));
    let later = known_of(&[source("crates/one/src/a.rs", "fn one() {}\n")]);
    ledger::settle(folder.path(), &later, &[], Column::Mutants)?;
    assert_eq!(ledger_text(folder.path(), "one")?, format!("{one} ~{one} src/a.rs one\n"));
    Ok(())
}

#[test]
fn settling_without_a_survey_drops_no_row_and_with_one_records_nothing_of_a_function_that_is_gone() -> Tested {
    let folder = tempdir()?;
    let known = known_of(&[source("crates/one/src/a.rs", "fn one() {}\nfn two() {}\n")]);
    ledger::adopt(folder.path(), &known, "crates/one")?;
    let (one, two) = (hash_of("fnone(){}"), hash_of("fntwo(){}"));
    let proven: Vec<&Known> = known.iter().filter(|known| known.name == "two").collect();
    ledger::settle(folder.path(), &[], &proven, Column::Mutants)?;
    assert_eq!(ledger_text(folder.path(), "one")?, format!("~{one} ~{one} src/a.rs one\n{two} ~{two} src/a.rs two\n"));
    let later = known_of(&[source("crates/one/src/a.rs", "fn one() {}\n")]);
    ledger::settle(folder.path(), &later, &proven, Column::Mutants)?;
    assert_eq!(ledger_text(folder.path(), "one")?, format!("~{one} ~{one} src/a.rs one\n"));
    Ok(())
}

#[test]
fn settling_writes_a_new_ledger_only_for_a_package_with_proof_or_one_already_adopted() -> Tested {
    let folder = tempdir()?;
    let known = known_of(&[source("crates/one/src/a.rs", "fn one() {}"), source("crates/two/src/a.rs", "fn two() {}")]);
    ledger::settle(folder.path(), &known, &[], Column::Attack)?;
    assert!(!folder.path().join("proof").exists());
    let proven: Vec<&Known> = known.iter().filter(|one| one.package == "crates/two").collect();
    ledger::settle(folder.path(), &known, &proven, Column::Attack)?;
    assert!(!ledger::adopted(folder.path(), "crates/one"));
    assert_eq!(ledger_text(folder.path(), "two")?, format!("- {} src/a.rs two\n", hash_of("fntwo(){}")));
    assert_eq!(ledger::packages(&known).into_iter().collect::<Vec<_>>(), ["crates/one", "crates/two"]);
    Ok(())
}

#[test]
fn a_ledger_that_cannot_be_written_is_an_error() -> Tested {
    let folder = tempdir()?;
    let blocking = folder.path().join("proof/ledger/one.txt.writing");
    fs::create_dir_all(&blocking)?;
    let known = known_of(&[source("crates/one/src/a.rs", "fn one() {}")]);
    let why = failure(fs::write(&blocking, ""));
    assert_eq!(failure(ledger::adopt(folder.path(), &known, "crates/one")), why);
    assert_ne!(why, "");
    Ok(())
}

#[test]
fn the_attributes_above_a_function_are_part_of_its_text() {
    let hash = |code: &str| known_of(&[source("crates/one/src/a.rs", code)]).first().map(|one| one.hash.clone());
    assert_eq!(hash("pub fn last() -> u8 { 1 }"), Some(hash_of("pubfnlast()->u8{1}")));
    assert_eq!(hash("#[must_use]\npub fn last() -> u8 { 1 }"), Some(hash_of("#[must_use]pubfnlast()->u8{1}")));
    assert_eq!(
        hash("#[cfg(unix)]\n#[must_use]\n\npub fn last() -> u8 { 1 }"),
        Some(hash_of("#[cfg(unix)]#[must_use]pubfnlast()->u8{1}"))
    );
}

#[test]
fn a_ledger_that_the_system_withholds_is_named_without_the_advice_to_restore_it() -> Tested {
    let folder = tempdir()?;
    let place = folder.path().join("proof/ledger/one.txt");
    std::fs::create_dir_all(&place)?;
    let why = failure(std::fs::read_to_string(&place));
    assert_ne!(why, "");
    assert_eq!(failure(ledger::read(folder.path(), "crates/one")), format!("proof/ledger/one.txt: {why}"));
    Ok(())
}
