use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use crate::common::{Tested, at, json, refused, sandbox, sift, text};

const DOC: &str =
    "# Top\n\nintro text\n\n## Alpha\n\nalpha body\n\n### Deep\n\ndeep body\n\n## Beta\n\nbeta Caf\u{e9} body\n";

fn ready(extra: &[(&str, &str)]) -> Result<crate::common::Sandbox, Box<dyn std::error::Error>> {
    let kit = sandbox()?;
    fs::write(kit.notes.join("outline.md"), DOC)?;
    for (name, body) in extra {
        fs::write(kit.notes.join(name), body)?;
    }
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    assert!(kit.home.starts_with(&kit.root));
    Ok(kit)
}

fn lines(read: &Value) -> Vec<String> {
    let shown = read.pointer("/documents/0/text").and_then(Value::as_str).unwrap_or_default();
    shown.lines().map(str::to_owned).collect()
}

fn read(home: &Path, arguments: &[&str]) -> Result<Value, Box<dyn std::error::Error>> {
    let mut all = vec!["read"];
    all.extend_from_slice(arguments);
    json(&sift(home, &all)?)
}

#[test]
fn read_with_outline_lists_the_headings_and_their_sections() -> Tested {
    let kit = ready(&[])?;
    let outline = read(&kit.home, &["notes/outline.md", "--outline"])?;
    assert_eq!(lines(&outline), ["1-15 # Top", "5-12 ## Alpha", "9-12 ### Deep", "13-15 ## Beta"]);
    let part = read(&kit.home, &["notes/outline.md:5-12", "--outline"])?;
    assert_eq!(lines(&part), ["5-12 ## Alpha", "9-12 ### Deep"]);
    Ok(())
}

#[test]
fn read_with_find_lists_the_numbered_lines_holding_the_text() -> Tested {
    let kit = ready(&[])?;
    let found = read(&kit.home, &["notes/outline.md", "--find", "CAFE"])?;
    assert_eq!(lines(&found), ["15: beta Caf\u{e9} body"]);
    let none = read(&kit.home, &["notes/outline.md", "--find", "nowhere"])?;
    assert_eq!(at(&none, "/documents/0/text"), json!(""));
    Ok(())
}

#[test]
fn a_find_cut_by_size_gives_a_pointer_to_the_rest() -> Tested {
    let rows = "row needle\n".repeat(30);
    let kit = ready(&[("rows.txt", &rows)])?;
    let cut = read(&kit.home, &["notes/rows.txt", "--find", "needle", "--size", "100"])?;
    let rest = at(&cut, "/documents/0/rest");
    let pointer = rest.as_str().ok_or("a pointer to the rest")?;
    assert!(pointer.starts_with("notes/rows.txt:"), "{pointer}");
    let next = read(&kit.home, &[pointer, "--find", "needle", "--size", "100"])?;
    let first = lines(&cut).len();
    assert!(first > 0 && first < 30 && !lines(&next).is_empty());
    Ok(())
}

#[test]
fn outline_and_find_together_are_refused_by_the_command_line() -> Tested {
    let kit = ready(&[])?;
    let output = sift(&kit.home, &["read", "notes/outline.md", "--outline", "--find", "x"])?;
    let (code, said) = refused(&output);
    assert_eq!(code, Some(2));
    assert!(said.contains("--outline") && said.contains("--find") && said.contains("cannot be used"), "{said}");
    Ok(())
}

#[test]
fn find_with_empty_text_is_reported_as_a_failed_pointer() -> Tested {
    let kit = ready(&[])?;
    let output = sift(&kit.home, &["read", "notes/outline.md", "--find", ""])?;
    assert_eq!(output.status.code(), Some(1), "a read with a failed pointer exits with one");
    let found: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(at(&found, "/documents"), json!([]));
    let reason = at(&found, "/failed/0/reason");
    assert!(reason.as_str().is_some_and(|reason| reason.contains("`find` holds no text")), "{found}");
    Ok(())
}
