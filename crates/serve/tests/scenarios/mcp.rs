use std::io::Cursor;
use std::sync::Arc;

use serde_json::{Value, json};
use sift_serve::client::Caller;
use sift_serve::home::{Remote, Source};
use sift_serve::mcp::served;
use sift_testkit::wire::{Fixed, Route, Shared};

use crate::common::{Site, Tested, at, folders, json as parsed, options};

const PAUSE: std::time::Duration = std::time::Duration::from_millis(600);

/// An MCP session over `lines`, on a home of two synced collections: every message the server wrote.
fn session(lines: &[String]) -> Result<Vec<Value>, Box<dyn std::error::Error>> {
    let site = Site::new()?;
    let (alpha, beta) = site.notes()?;
    let home = site.home("home");
    home.write(&folders(&[("alpha", &alpha), ("beta", &beta)]))?;
    let caller = Arc::new(Caller::new(home, options()));
    run(&caller, lines).map(|messages| messages.1)
}

fn run(caller: &Arc<Caller>, lines: &[String]) -> Result<(String, Vec<Value>), Box<dyn std::error::Error>> {
    let out = Shared::default();
    let mut input = Cursor::new(lines.join("\n").into_bytes());
    served(caller, &mut input, Box::new(out.clone()))?;
    let raw = out.text();
    assert!(raw.is_empty() || raw.ends_with('\n'), "every message ends with a newline");
    let messages = raw.lines().map(serde_json::from_str::<Value>).collect::<Result<Vec<Value>, _>>()?;
    Ok((raw, messages))
}

fn message(id: u64, method: &str, params: &Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string()
}

fn called(id: u64, tool: &str, arguments: &Value) -> String {
    message(id, "tools/call", &json!({ "name": tool, "arguments": arguments }))
}

fn reply(messages: &[Value], id: u64) -> Result<&Value, String> {
    messages
        .iter()
        .find(|one| one.get("id") == Some(&json!(id)))
        .ok_or_else(|| format!("no answer to {id}: {messages:?}"))
}

fn tool_text(messages: &[Value], id: u64) -> Result<(bool, String), Box<dyn std::error::Error>> {
    let result = reply(messages, id)?;
    Ok((result.pointer("/result/isError") == Some(&json!(true)), at(result, "/result/content/0/text")))
}

#[test]
fn initialize_echoes_a_supported_version_and_answers_any_other_with_the_newest_legacy_one() -> Tested {
    let lines: Vec<String> = [(1, "2025-06-18"), (2, "2024-11-05"), (3, "1999-01-01"), (4, "")]
        .iter()
        .map(|(id, version)| message(*id, "initialize", &json!({ "protocolVersion": version })))
        .chain([message(5, "initialize", &Value::Null)])
        .collect();
    let messages = session(&lines)?;
    let versions: Vec<String> =
        (1..=5).map(|id| at(reply(&messages, id).unwrap_or(&Value::Null), "/result/protocolVersion")).collect();
    assert_eq!(versions, ["2025-06-18", "2024-11-05", "2025-11-25", "2025-11-25", "2025-11-25"]);
    let first = reply(&messages, 1)?;
    assert_eq!(at(first, "/result/serverInfo/name"), "sift");
    assert_eq!(first.pointer("/result/capabilities/tools/listChanged"), Some(&json!(false)));
    assert!(at(first, "/result/instructions").contains("Search and read"));
    Ok(())
}

#[test]
fn a_notification_a_request_without_an_id_and_a_response_get_no_answer() -> Tested {
    let lines = [
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string(),
        json!({ "jsonrpc": "2.0", "method": "tools/list" }).to_string(),
        json!({ "jsonrpc": "2.0", "id": 9, "result": {} }).to_string(),
        json!({ "jsonrpc": "2.0", "id": 9, "error": { "code": 1, "message": "no" } }).to_string(),
        String::new(),
        "   ".to_owned(),
    ];
    assert_eq!(session(&lines)?, Vec::<Value>::new());
    Ok(())
}

#[test]
fn a_batch_a_bad_id_a_missing_method_or_version_are_invalid_requests_answered_with_the_id_if_any() -> Tested {
    let lines = [
        json!([{ "jsonrpc": "2.0", "id": 1, "method": "ping" }]).to_string(),
        json!({ "jsonrpc": "2.0", "id": null, "method": "ping" }).to_string(),
        json!({ "jsonrpc": "2.0", "id": true, "method": "ping" }).to_string(),
        json!({ "jsonrpc": "2.0", "id": 4 }).to_string(),
        json!({ "jsonrpc": "2.0" }).to_string(),
        json!({ "id": 6, "method": "ping" }).to_string(),
        json!({ "jsonrpc": "1.0", "id": "seven", "method": "ping" }).to_string(),
    ];
    let messages = session(&lines)?;
    let field = |one: &Value, at: &str| one.pointer(at).cloned().unwrap_or_default();
    let said: Vec<(Value, Value)> = messages.iter().map(|one| (field(one, "/id"), field(one, "/error/code"))).collect();
    let ids = [Value::Null, Value::Null, Value::Null, json!(4), Value::Null, json!(6), json!("seven")];
    assert_eq!(said, ids.into_iter().map(|id| (id, json!(-32_600))).collect::<Vec<_>>());
    let first = messages.first().map(|one| field(one, "/error/message"));
    assert_eq!(first, Some(json!("Invalid Request: batches are not taken: send one message a line")));
    Ok(())
}

#[test]
fn tools_list_holds_the_four_tools_each_with_an_input_schema() -> Tested {
    let messages = session(&[message(1, "tools/list", &Value::Null)])?;
    let tools = reply(&messages, 1)?.pointer("/result/tools").and_then(Value::as_array).ok_or("a tools list")?;
    let names: Vec<String> = tools.iter().map(|tool| at(tool, "/name")).collect();
    assert_eq!(names, ["search", "read", "collections", "sync"]);
    for tool in tools {
        assert_eq!(at(tool, "/inputSchema/type"), "object", "{tool}");
        assert_eq!(tool.pointer("/inputSchema/additionalProperties"), Some(&json!(false)));
        assert!(!at(tool, "/description").is_empty() && !at(tool, "/title").is_empty());
    }
    assert_eq!(at(reply(&messages, 1)?, "/result/resultType"), "complete");
    Ok(())
}

#[test]
fn every_tool_can_be_called_and_answers_with_json_text() -> Tested {
    let lines = [
        called(1, "sync", &json!({ "wait": "words" })),
        called(2, "collections", &json!({})),
        called(
            3,
            "search",
            &json!({ "query": ["wireguard", "authenticator"], "collections": ["alpha"], "size": 5000 }),
        ),
        called(4, "read", &json!({ "pointers": "alpha/vpn.md", "size": 5000 })),
    ];
    let site = Site::new()?;
    let (alpha, beta) = site.notes()?;
    let home = site.home("home");
    home.write(&folders(&[("alpha", &alpha), ("beta", &beta)]))?;
    let caller = Arc::new(Caller::new(home, options()));
    let (_, synced) = run(&caller, lines.get(..1).unwrap_or_default())?;
    assert!(!tool_text(&synced, 1)?.0);
    let (_, messages) = run(&caller, lines.get(1..).unwrap_or_default())?;
    let (error, text) = tool_text(&messages, 2)?;
    assert!(!error, "{text}");
    let collections = parsed(text.as_bytes())?;
    assert_eq!(collections.pointer("/collections/0/documents"), Some(&json!(2)));
    let found = parsed(tool_text(&messages, 3)?.1.as_bytes())?;
    assert_eq!(found.pointer("/hits").and_then(Value::as_array).map(Vec::len), Some(2), "{found}");
    assert!(found.pointer("/hits/0/for").is_some(), "several phrasings name which found a hit");
    let read = parsed(tool_text(&messages, 4)?.1.as_bytes())?;
    assert!(at(&read, "/documents/0/text").contains("wireguard"), "{read}");
    assert_eq!(at(reply(&messages, 4)?, "/result/resultType"), "complete");
    Ok(())
}

#[test]
fn a_tool_that_does_not_exist_or_is_misused_is_a_result_with_is_error_not_a_protocol_error() -> Tested {
    let lines = [
        called(1, "delete", &json!({})),
        called(2, "status", &json!({})),
        message(3, "tools/call", &json!({ "arguments": {} })),
        called(4, "search", &json!({ "nope": 1 })),
        called(5, "search", &json!({ "query": "x", "size": 1_000_001 })),
        called(6, "sync", &json!({ "wait": "later" })),
        called(7, "search", &json!({ "query": "x", "collections": ["zeta"] })),
        called(8, "collections", &json!({ "x": 1 })),
    ];
    let messages = session(&lines)?;
    let wanted = [
        (1, "there is no tool `delete`: the tools are search, read, collections and sync"),
        (2, "there is no tool `status`"),
        (3, "the call names no tool"),
        (4, "unknown key `nope`"),
        (5, "from 0 to 1000000"),
        (6, "`wait` is `later`"),
        (7, "there is no collection `zeta`"),
        (8, "unknown key `x`"),
    ];
    for (id, text) in wanted {
        let (error, said) = tool_text(&messages, id)?;
        assert!(error && said.contains(text), "{id}: `{said}` lacks `{text}`");
        assert!(reply(&messages, id)?.get("error").is_none());
    }
    Ok(())
}

#[test]
fn the_deadline_of_a_search_cannot_be_set_through_mcp() -> Tested {
    let messages = session(&[called(1, "search", &json!({ "query": "wireguard", "deadline_ms": 99_999_999 }))])?;
    let (error, said) = tool_text(&messages, 1)?;
    assert!(!error, "{said}");
    Ok(())
}

#[test]
fn protocol_errors_carry_their_codes_and_ids() -> Tested {
    let meta = json!({ "_meta": { "io.modelcontextprotocol/protocolVersion": "1999-01-01" } });
    let lines = [
        message(1, "resources/list", &Value::Null),
        "this is not json".to_owned(),
        message(3, "tools/list", &meta),
        "{}".to_owned(),
        message(5, "tools/list", &json!({ "_meta": { "io.modelcontextprotocol/protocolVersion": "2026-07-28" } })),
    ];
    let messages = session(&lines)?;
    let unknown = reply(&messages, 1)?;
    assert_eq!(unknown.pointer("/error/code"), Some(&json!(-32_601)));
    assert_eq!(at(unknown, "/error/message"), "Method not found: resources/list");
    let garbled: Vec<Value> = messages
        .iter()
        .filter(|one| one.get("id") == Some(&Value::Null))
        .map(|one| one.pointer("/error/code").cloned().unwrap_or_default())
        .collect();
    assert_eq!(garbled, [json!(-32_700), json!(-32_600)], "not JSON is a parse error, an empty object no request");
    let unsupported = reply(&messages, 3)?;
    assert_eq!(unsupported.pointer("/error/code"), Some(&json!(-32_022)));
    assert_eq!(at(unsupported, "/error/data/requested"), "1999-01-01");
    let supported = unsupported.pointer("/error/data/supported").and_then(Value::as_array).ok_or("a list")?;
    assert_eq!(
        supported.iter().filter_map(Value::as_str).collect::<Vec<_>>(),
        ["2026-07-28", "2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"]
    );
    assert!(reply(&messages, 5)?.get("result").is_some(), "the newest version is supported");
    Ok(())
}

#[test]
fn discover_and_ping_answer_without_touching_the_engine() -> Tested {
    let messages = session(&[message(1, "server/discover", &Value::Null), message(2, "ping", &Value::Null)])?;
    let found = reply(&messages, 1)?;
    assert_eq!(at(found, "/result/resultType"), "complete");
    assert_eq!(found.pointer("/result/supportedVersions").and_then(Value::as_array).map(Vec::len), Some(5));
    assert_eq!(at(found, "/result/_meta/io.modelcontextprotocol~1serverInfo/name"), "sift");
    assert_eq!(reply(&messages, 2)?.get("result"), Some(&json!({})));
    Ok(())
}

#[test]
fn string_ids_are_echoed_and_every_message_is_one_line() -> Tested {
    let site = Site::new()?;
    let (alpha, _) = site.notes()?;
    let home = site.home("home");
    home.write(&folders(&[("alpha", &alpha)]))?;
    let caller = Arc::new(Caller::new(home, options()));
    let before =
        [json!({ "jsonrpc": "2.0", "id": "abc", "method": "ping" }).to_string(), called(2, "sync", &json!({}))];
    let (raw, messages) = run(&caller, &before)?;
    assert_eq!(raw.lines().count(), 2);
    assert!(messages.iter().any(|one| one.get("id") == Some(&json!("abc"))));
    let (raw, messages) = run(&caller, &[called(3, "read", &json!({ "pointers": "alpha/vpn.md" }))])?;
    let (_, text) = tool_text(&messages, 3)?;
    assert!(text.contains("wireguard") && text.contains("\\n"), "{text}");
    assert_eq!(raw.lines().count(), 1, "the newlines of a document are escaped inside its message");
    assert!(!raw.contains('\r'), "no carriage returns inside a message");
    Ok(())
}

#[test]
fn at_the_end_of_input_the_calls_still_in_flight_are_answered_before_it_returns() -> Tested {
    let lines: Vec<String> = (1..=8).map(|id| called(id, "sync", &json!({ "wait": "meaning" }))).collect();
    let messages = session(&lines)?;
    for id in 1..=8 {
        let (error, text) = tool_text(&messages, id)?;
        assert!(!error, "{text}");
    }
    assert_eq!(messages.len(), 8);
    Ok(())
}

#[test]
fn a_session_that_is_given_nothing_writes_nothing() -> Tested {
    assert_eq!(session(&[])?, Vec::<Value>::new());
    Ok(())
}

#[test]
fn a_seventeenth_call_in_flight_is_refused_at_once_while_the_sixteen_before_it_are_answered() -> Tested {
    let routes = vec![Route { path: "/v1/sync", status: 200, body: "{\"synced\": []}".to_owned() }];
    let slow = Fixed::slow(routes, PAUSE)?;
    let site = Site::new()?;
    let home = site.home("home");
    let mut config = folders(&[]);
    let remote = Remote { address: slow.address.clone(), token: "t".to_owned(), collection: "docs".to_owned() };
    config.collections.insert("far".to_owned(), Source::Remote(remote));
    home.write(&config)?;
    let caller = Arc::new(Caller::new(home, options()));
    let lines: Vec<String> = (1..=17).map(|id| called(id, "sync", &json!({ "collections": ["far"] }))).collect();
    let (_, messages) = run(&caller, &lines)?;
    assert_eq!(messages.len(), 17);
    let refused: Vec<u64> = (1..=17)
        .filter(|id| {
            tool_text(&messages, *id).is_ok_and(|(error, text)| error && text.contains("too many calls at once"))
        })
        .collect();
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refused.first(), Some(&17), "the calls are taken in order, so the last one is refused");
    for id in 1..=16 {
        assert!(!tool_text(&messages, id)?.0, "{id}");
    }
    Ok(())
}

fn ping_padded_to(length: usize) -> String {
    let bare = "{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"ping\",\"pad\":\"\"}".len();
    format!("{{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"ping\",\"pad\":\"{}\"}}", "x".repeat(length - bare))
}

fn errors(messages: &[Value]) -> usize {
    messages.iter().filter(|one| one.pointer("/error/code") == Some(&json!(-32_700))).count()
}

#[test]
fn a_line_over_eight_mib_is_answered_once_with_a_parse_error_and_skipped_to_its_end() -> Tested {
    let lines = [message(1, "ping", &Value::Null), ping_padded_to(17 << 20), message(2, "ping", &Value::Null)];
    let messages = session(&lines)?;
    assert_eq!(messages.len(), 3, "{messages:?}");
    assert_eq!(errors(&messages), 1);
    assert!(reply(&messages, 1)?.get("result").is_some() && reply(&messages, 2)?.get("result").is_some());
    let garbled = messages.iter().find(|one| one.get("id") == Some(&Value::Null)).ok_or("a parse error")?;
    assert_eq!(at(garbled, "/error/message"), "Parse error: the line is longer than 8 MiB");
    Ok(())
}

#[test]
fn a_line_of_exactly_eight_mib_with_its_newline_is_read_and_one_byte_more_is_not() -> Tested {
    let most = 8 << 20;
    let fits = session(&[ping_padded_to(most - 1), message(2, "ping", &Value::Null)])?;
    assert_eq!((errors(&fits), fits.len()), (0, 2), "{} messages", fits.len());
    let over = session(&[ping_padded_to(most), message(2, "ping", &Value::Null)])?;
    assert_eq!((errors(&over), over.len()), (1, 2));
    assert!(reply(&over, 2)?.get("result").is_some());
    Ok(())
}

#[test]
fn a_last_line_over_eight_mib_that_never_ends_is_answered_once() -> Tested {
    let messages = session(&[message(1, "ping", &Value::Null), ping_padded_to(9 << 20)])?;
    assert_eq!((errors(&messages), messages.len()), (1, 2));
    Ok(())
}

#[test]
fn a_tool_called_without_arguments_runs_with_none() -> Tested {
    let call = message(1, "tools/call", &json!({ "name": "collections" }));
    let messages = session(&[call])?;
    let (error, text) = tool_text(&messages, 1)?;
    assert!(!error, "{text}");
    assert_eq!(parsed(text.as_bytes())?.pointer("/collections/0/name"), Some(&json!("alpha")));
    Ok(())
}
