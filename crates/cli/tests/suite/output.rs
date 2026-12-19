use std::fs;

use crate::common::{Tested, command, refused, sandbox};

#[test]
fn an_answer_that_cannot_be_written_ends_the_program_with_one_and_says_why() -> Tested {
    let kit = sandbox()?;
    let unwritable = if std::env::consts::OS == "windows" {
        fs::File::open(kit.notes.join("harbor.md"))?
    } else {
        fs::OpenOptions::new().write(true).open("/dev/full")?
    };
    let output = command(Some(&kit.home), &["stop"]).stdout(unwritable).output()?;
    assert_eq!(output.stdout, b"");
    let (code, said) = refused(&output);
    assert_eq!(code, Some(1));
    assert!(said.starts_with("sift: "), "{said}");
    Ok(())
}
