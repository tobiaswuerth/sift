use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use sift_testkit::wire::request;

use crate::mcp::conversed;
use crate::rig::{Tested, at, json, refused, sandbox, sift, text};
use crate::smoke::ONE_DOT;

const DOC: &str =
    "# Top\n\nintro text\n\n## Alpha\n\nalpha body\n\n### Deep\n\ndeep body\n\n## Beta\n\nbeta Caf\u{e9} body\n";

fn ready(extra: &[(&str, &str)]) -> Result<crate::rig::Sandbox, Box<dyn std::error::Error>> {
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

#[test]
fn a_picture_and_an_empty_note_say_through_every_door_why_they_hold_no_text() -> Tested {
    let kit = ready(&[("empty.md", "")])?;
    fs::write(kit.notes.join("quay.bmp"), ONE_DOT)?;
    json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    let failed = json!([
        { "pointer": "notes/quay.bmp",
          "reason": "`notes/quay.bmp` holds no text: 1 page is not read, as no reading model was set: \
                     set one and sync again" },
        { "pointer": "notes/empty.md", "reason": "`notes/empty.md` is empty: it holds no text to read" },
    ]);
    let pointers = json!({ "pointers": ["notes/quay.bmp", "notes/empty.md"] });
    let output = sift(&kit.home, &["read", "notes/quay.bmp", "notes/empty.md"])?;
    assert_eq!(output.status.code(), Some(1), "a read with a failed pointer exits with one");
    let printed: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(at(&printed, "/failed"), failed, "the command line");

    let door: Value = serde_json::from_slice(&fs::read(kit.home.join("door.json"))?)?;
    let (address, token) = (at(&door, "/address"), at(&door, "/token"));
    let address = address.as_str().ok_or("an address")?;
    let answer = request(address, "/v1/read", token.as_str(), &pointers.to_string())?;
    let answered: Value = serde_json::from_slice(&answer.body)?;
    assert_eq!(at(&answered, "/failed"), failed, "HTTP");

    let asked = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": "read", "arguments": pointers } });
    let answers = conversed(&kit.home, &format!("{asked}\n"))?;
    let told = at(answers.first().ok_or("an answer")?, "/result/content/0/text");
    let told: Value = serde_json::from_str(told.as_str().ok_or("a text")?)?;
    assert_eq!(at(&told, "/failed"), failed, "MCP");
    Ok(())
}
