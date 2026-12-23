use std::path::Path;

use serde_json::{Value, json};
use sift_engine::call::MOST_POINTERS;
use sift_testkit::golden::assert_golden;

use crate::mcp::{message, reply, session};
use crate::rig::{Tested, at};

const MOST_TOOL_CHARS: usize = 4_000;

#[test]
fn the_tool_definitions_are_pinned_and_fit_the_character_limit() -> Tested {
    let messages = session(&[
        message(1, "initialize", &json!({ "protocolVersion": "2025-06-18" })),
        message(2, "tools/list", &Value::Null),
    ])?;
    let tools = reply(&messages, 2)?.pointer("/result/tools").cloned().ok_or("a tools list")?;
    let instructions = at(reply(&messages, 1)?, "/result/instructions");
    let shown = json!({ "instructions": instructions, "tools": tools });
    let text = format!("{}\n", serde_json::to_string_pretty(&shown)?);
    assert_golden(Path::new(env!("CARGO_MANIFEST_DIR")), "tools.txt", &text);
    let read = at(&shown, "/tools/1/description");
    assert!(read.contains(&format!("up to {MOST_POINTERS}/call")), "{read}");
    let chars = serde_json::to_string(shown.get("tools").ok_or("tools in the pinned text")?)?.chars().count();
    assert!(chars <= MOST_TOOL_CHARS, "the tool definitions hold {chars} characters, over {MOST_TOOL_CHARS}");
    Ok(())
}
