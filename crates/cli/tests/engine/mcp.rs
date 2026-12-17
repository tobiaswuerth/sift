use std::io::Write;
use std::process::Stdio;

use serde_json::{Value, json};

use crate::common::{Tested, at, command, sandbox, sift, text};

const LINES: [&str; 3] = [
    r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#,
    r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
    r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"search","arguments":{"query":["amber"]}}}"#,
];

#[test]
fn an_agent_initializes_lists_the_tools_and_searches_over_standard_streams() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    sift(&kit.home, &["sync", "--wait", "words"])?;
    let mut child = command(Some(&kit.home), &["mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().ok_or("stdin")?;
    input.write_all(LINES.join("\n").as_bytes())?;
    input.write_all(b"\n")?;
    drop(input);
    let output = child.wait_with_output()?;
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
    let answers: Vec<Value> =
        String::from_utf8(output.stdout)?.lines().map(serde_json::from_str).collect::<Result<_, _>>()?;
    assert_eq!(answers.iter().map(|answer| at(answer, "/id")).collect::<Vec<_>>(), [json!(1), json!(2), json!(3)]);
    assert_eq!(at(answers.first().ok_or("initialize")?, "/result/serverInfo/name"), json!("sift"));
    let tools = at(answers.get(1).ok_or("tools")?, "/result/tools");
    let names: Vec<&str> =
        tools.as_array().into_iter().flatten().filter_map(|tool| tool.get("name")?.as_str()).collect();
    assert!(names.contains(&"search") && names.contains(&"read"), "{names:?}");
    let called = answers.get(2).ok_or("call")?;
    assert!(called.get("error").is_none(), "{called}");
    assert!(called.to_string().contains("harbor.md"), "{called}");
    assert!(!kit.home.join("door.json").exists());
    Ok(())
}

#[test]
fn a_garbled_line_is_answered_and_the_session_ends_cleanly_at_the_end_of_input() -> Tested {
    let kit = sandbox()?;
    let mut child = command(Some(&kit.home), &["mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().ok_or("stdin")?;
    input.write_all(b"not json\n{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"ping\"}\n")?;
    drop(input);
    let output = child.wait_with_output()?;
    assert_eq!(output.status.code(), Some(0));
    let answers: Vec<Value> =
        String::from_utf8(output.stdout)?.lines().map(serde_json::from_str).collect::<Result<_, _>>()?;
    assert_eq!(answers.len(), 2, "{answers:?}");
    assert!(answers.first().is_some_and(|answer| answer.get("error").is_some()));
    assert_eq!(at(answers.get(1).ok_or("ping")?, "/id"), json!(7));
    Ok(())
}
