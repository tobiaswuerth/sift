use std::io::Cursor;
use std::sync::Arc;

use serde_json::{Value, json};
use sift_serve::client::Caller;
use sift_serve::home::{Config, Source};
use sift_testkit::wire::Shared;

use crate::common::{Tested, at, options};
use crate::shelf::{DOC, home_in};

/// The messages of each batch of lines, run one after another on one caller (the calls of a batch run together).
fn session(batches: &[Vec<String>]) -> Result<Vec<Vec<Value>>, Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data)?;
    std::fs::write(data.join("n.md"), DOC)?;
    std::fs::write(data.join("a.md"), "---\nyear: 2020\n---\nthe gull cries")?;
    std::fs::write(data.join("b.md"), "---\nyear: 2024\n---\na gull in flight")?;
    let home = home_in(&dir.path().join("home"));
    let mut config = Config::default();
    config.collections.insert("docs".to_owned(), Source::Folder(data));
    home.write(&config)?;
    let caller = Arc::new(Caller::new(home, options()));

    batches.iter().map(|lines| run(&caller, lines)).collect()
}

fn message(id: u64, method: &str, params: &Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string()
}

fn called(id: u64, tool: &str, arguments: &Value) -> String {
    message(id, "tools/call", &json!({ "name": tool, "arguments": arguments }))
}

fn reply(messages: &[Value], id: u64) -> Result<&Value, String> {
    messages.iter().find(|one| one.get("id") == Some(&json!(id))).ok_or_else(|| format!("no answer to {id}"))
}

fn tool(messages: &[Value], name: &str) -> Result<Value, String> {
    let tools = reply(messages, 1)?.pointer("/result/tools").and_then(Value::as_array).cloned().unwrap_or_default();
    tools.into_iter().find(|one| at(one, "/name") == name).ok_or_else(|| format!("no tool {name}"))
}

#[test]
fn the_tool_schemas_offer_where_outline_and_find() -> Tested {
    let messages = session(&[vec![message(1, "tools/list", &json!({}))]])?.concat();
    let read = tool(&messages, "read")?;
    for key in ["outline", "find"] {
        assert!(read.pointer(&format!("/inputSchema/properties/{key}")).is_some(), "{key}: {read}");
    }
    assert_eq!(at(&read, "/inputSchema/properties/outline/type"), "boolean");
    assert_eq!(at(&read, "/inputSchema/properties/find/type"), "string");
    let search = tool(&messages, "search")?;
    assert_eq!(at(&search, "/inputSchema/properties/where/type"), "string");
    Ok(())
}

#[test]
fn a_tool_call_reads_an_outline_and_searches_with_where() -> Tested {
    let first = vec![called(1, "sync", &json!({ "wait": "words" }))];
    let second = vec![
        called(2, "read", &json!({ "pointers": ["docs/n.md"], "outline": true })),
        called(3, "search", &json!({ "query": "gull", "where": "year >= 2022" })),
        called(4, "read", &json!({ "pointers": ["docs/n.md"], "outline": true, "find": "x" })),
    ];
    let messages = session(&[first, second])?.concat();
    let text = |id: u64| at(reply(&messages, id).unwrap_or(&Value::Null), "/result/content/0/text");
    let outline: Value = serde_json::from_str(&text(2))?;
    assert_eq!(at(&outline, "/documents/0/text").lines().next(), Some("1-15 # Top"), "{outline}");
    let found: Value = serde_json::from_str(&text(3))?;
    let hits = found.get("hits").and_then(Value::as_array).ok_or("hits")?;
    assert_eq!(hits.len(), 1);
    assert!(at(hits.first().unwrap_or(&Value::Null), "/at").starts_with("docs/b.md:"), "{found}");
    assert_eq!(reply(&messages, 4)?.pointer("/result/isError"), Some(&json!(true)));
    assert!(text(4).contains("not both"), "{}", text(4));
    Ok(())
}

fn run(caller: &Arc<Caller>, lines: &[String]) -> Result<Vec<Value>, Box<dyn std::error::Error>> {
    let out = Shared::default();
    let mut input = Cursor::new(lines.join("\n").into_bytes());
    sift_serve::mcp::served(caller, &mut input, Box::new(out.clone()))?;
    Ok(out.text().lines().map(serde_json::from_str::<Value>).collect::<Result<Vec<_>, _>>()?)
}
