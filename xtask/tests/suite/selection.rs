use std::io;
use std::path::Path;

use tempfile::tempdir;
use xtask::mutations::{self, Selection};
use xtask::proof::{self, Tool};

use crate::mutations::{CAUGHT, Ended, MISSED, report};
use crate::proof::{adopted, hash_of, ledger};
use crate::{Tested, fail, heard, put};

const CODE: &str = "pub struct Held<A, B> {\n    pub one: A,\n    pub other: B,\n}\nimpl Held<Vec<u8>, u8> {\n    pub fn kept(&self) -> bool {\n        true\n    }\n}\n#[cfg(unix)]\npub fn told() -> bool {\n    true\n}\n#[cfg(not(unix))]\npub fn told() -> bool {\n    true\n}\n";
const SURVIVED: &str = "mutants survived: add the test that tells each from the original";

fn mutated(root: &Path, selection: &Selection) -> io::Result<i32> {
    let chosen = mutations::mutating(root, selection, &[])?.arg("--list").output()?;
    let lines = String::from_utf8_lossy(&chosen.stdout);
    let summary = |line: &str| if line.contains("told") { MISSED } else { CAUGHT };
    let ends: Vec<Ended<'_>> = lines.lines().map(|line| Ended { line, summary: summary(line) }).collect();
    report(root, &ends)?;
    Ok(2)
}

#[test]
fn the_real_tool_chooses_the_mutants_of_a_twin_and_of_a_method_of_a_nested_type_by_their_places() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "Cargo.toml", "[workspace]\nmembers = [\"crates/one\"]\nresolver = \"3\"\n")?;
    put(root, "crates/one/Cargo.toml", "[package]\nname = \"one\"\nversion = \"0.0.0\"\nedition = \"2024\"\n")?;
    adopted(root, CODE)?;
    let tool = Tool { root, list: &mutations::listing, mutate: &mutated, excused: &[], clock: &crate::Still };
    let row = if cfg!(unix) { 12 } else { 16 };
    let survivor = format!("crates/one/src/lib.rs:{row}:5: replace told -> bool with false");
    let recorded = "recorded as proven: 1 of 2 functions; the others stay owed";
    let said = fail(&["2 functions are mutated", survivor.as_str(), SURVIVED, recorded]);
    assert_eq!(heard(|say| proof::prove(&tool, "crates/one", say)), said);
    let marks = ledger(root)?;
    let kept = hash_of("pubfnkept(&self)->bool{true}");
    assert!(marks.starts_with(&format!("{kept} ~{kept} src/lib.rs Held::kept\n~")), "{marks}");
    assert_eq!(marks.matches('~').count(), 5);
    Ok(())
}
