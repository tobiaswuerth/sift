use std::fs;
use std::path::Path;

use tempfile::tempdir;
use xtask::proof::{self, Selection, Tool};

use crate::proof::{adopted, mutating};
use crate::{Tested, fail, failure, heard, pass};

#[test]
fn surviving_debt_passes_but_a_debt_run_that_breaks_fails_the_step() -> Tested {
    let burning = "1 inherited functions are mutated to burn down the debt";
    let cases = [
        (
            Some(2),
            pass(&[
                burning,
                "mutants of inherited functions survived: they stay debt until a test tells them from the original",
            ]),
        ),
        (Some(4), fail(&[burning, "the tests fail before anything is mutated: make them pass first"])),
        (Some(1), fail(&[burning, "cargo mutants ended with code 1"])),
        (None, fail(&[burning, "cargo mutants did not start: install it as AGENTS.md says"])),
    ];
    for (code, expected) in cases {
        let folder = tempdir()?;
        adopted(folder.path(), "fn alpha() {}")?;
        let ended = |_: &Path, _: &Selection| code;
        assert_eq!(mutating(folder.path(), &ended), expected, "{code:?}");
    }
    Ok(())
}

#[test]
fn a_ledger_that_is_no_text_or_holds_a_broken_line_fails_the_step_and_stays_as_it_was() -> Tested {
    for written in [&[0xff_u8, 0xfe][..], b"~abc ~abc\n"] {
        let folder = tempdir()?;
        let root = folder.path();
        adopted(root, "fn alpha() {}")?;
        let file = root.join("proof/ledger").join("one.txt");
        fs::write(&file, written)?;
        let why = String::from_utf8(written.to_vec()).map_or_else(
            |_| failure(fs::read_to_string(&file)),
            |_| format!("{}:1 holds no mutation mark, attack mark and function", file.display()),
        );
        let said = format!("the ledger cannot be read: {why}");
        let caught = |_: &Path, _: &Selection| Some(0);
        assert_eq!(mutating(root, &caught), fail(&[said.as_str()]));
        assert_eq!(heard(|say| proof::attack(root, &[], say)), fail(&[said.as_str()]));
        assert_eq!(heard(|say| proof::debt(root, say)), fail(&[said.as_str()]));
        let proving = Tool { root, mutate: &caught, excused: &[] };
        assert_eq!(heard(|say| proof::prove(&proving, "crates/one", say)), fail(&[said.as_str()]));
        assert_eq!(fs::read(&file)?, written);
    }
    Ok(())
}
