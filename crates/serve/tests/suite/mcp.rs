use std::io::Cursor;
use std::sync::Arc;

use serde_json::{Value, json};
use sift_engine::config::{Origin, Remote, Secret};
use sift_serve::client::Caller;
use sift_serve::mcp::{MCP_DRAIN, serve};
use sift_testkit::wire::{Fixed, Route, Shared};

use crate::rig::{Engines, Rig, Tested, at, caller, json as parsed};

const MOST_FLIGHT: u64 = 16;
const SLOW: std::time::Duration = std::time::Duration::from_millis(150);

pub(crate) struct Held {
    _rig: Rig,
    _engines: Arc<Engines>,
    pub(crate) caller: Arc<Caller>,
}

pub(crate) fn held() -> Result<Held, Box<dyn std::error::Error>> {
    let rig = Rig::seeded()?;
    let engines = Engines::new();
    let caller = Arc::new(caller(&rig.home, &engines));
    Ok(Held { _rig: rig, _engines: engines, caller })
}

pub(crate) fn run(caller: &Arc<Caller>, lines: &[String]) -> Result<(String, Vec<Value>), Box<dyn std::error::Error>> {
    let out = Shared::default();
    let mut input = Cursor::new(lines.join("\n").into_bytes());
    serve(caller, &mut input, Box::new(out.clone()), MCP_DRAIN)?;
    let raw = out.text();
    assert!(raw.is_empty() || raw.ends_with('\n'), "every message ends with a newline");
    let messages = raw.lines().map(serde_json::from_str::<Value>).collect::<Result<Vec<Value>, _>>()?;
    Ok((raw, messages))
}

pub(crate) fn session(lines: &[String]) -> Result<Vec<Value>, Box<dyn std::error::Error>> {
    let held = held()?;
    run(&held.caller, lines).map(|messages| messages.1)
}

pub(crate) fn message(id: u64, method: &str, params: &Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string()
}

pub(crate) fn called(id: u64, tool: &str, arguments: &Value) -> String {
    message(id, "tools/call", &json!({ "name": tool, "arguments": arguments }))
}

pub(crate) fn reply(messages: &[Value], id: u64) -> Result<&Value, String> {
    messages
        .iter()
        .find(|one| one.get("id") == Some(&json!(id)))
        .ok_or_else(|| format!("no answer to {id}: {messages:?}"))
}

pub(crate) fn tool_text(messages: &[Value], id: u64) -> Result<(bool, String), Box<dyn std::error::Error>> {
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
    assert!(at(first, "/result/instructions").starts_with("Search and read the owner's indexed documents."));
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
        json!({ "jsonrpc": "2.0", "id": 8, "method": "ping", "params": 5 }).to_string(),
        "5".to_owned(),
    ];
    let messages = session(&lines)?;
    let field = |one: &Value, at: &str| one.pointer(at).cloned().unwrap_or_default();
    let said: Vec<(Value, Value)> = messages.iter().map(|one| (field(one, "/id"), field(one, "/error/code"))).collect();
    let ids =
        [Value::Null, Value::Null, Value::Null, json!(4), Value::Null, json!(6), json!("seven"), json!(8), Value::Null];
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
        assert_ne!(at(tool, "/description"), "");
        assert_ne!(at(tool, "/title"), "");
    }
    let hints: Vec<Value> =
        tools.iter().filter_map(|tool| tool.pointer("/annotations/readOnlyHint").cloned()).collect();
    assert_eq!(hints, [json!(true), json!(true), json!(true), json!(false)]);
    assert_eq!(at(reply(&messages, 1)?, "/result/resultType"), "complete");
    Ok(())
}

#[test]
fn the_tool_schemas_offer_where_outline_and_find() -> Tested {
    let messages = session(&[message(1, "tools/list", &Value::Null)])?;
    let tools = reply(&messages, 1)?.pointer("/result/tools").and_then(Value::as_array).ok_or("a tools list")?;
    let properties = |name: &str| -> Vec<String> {
        let tool = tools.iter().find(|tool| at(tool, "/name") == name);
        let found = tool.and_then(|tool| tool.pointer("/inputSchema/properties")).and_then(Value::as_object);
        found.map_or_default(|map| map.keys().cloned().collect::<std::collections::BTreeSet<_>>().into_iter().collect())
    };
    assert_eq!(properties("search"), ["collections", "compact", "fields", "query", "size", "where"]);
    assert_eq!(properties("read"), ["fields", "find", "outline", "pointers", "size"]);
    assert_eq!(properties("sync"), ["collections"]);
    Ok(())
}

fn property(tools: &[Value], tool: &str, key: &str) -> Result<Value, String> {
    let found = tools.iter().find(|one| at(one, "/name") == tool);
    found
        .and_then(|one| one.pointer("/inputSchema/properties"))
        .and_then(|properties| properties.get(key))
        .cloned()
        .ok_or_else(|| format!("no property {key} of {tool}"))
}

#[test]
fn the_tool_schemas_give_the_shape_of_queries_pointers_and_size() -> Tested {
    let messages = session(&[message(1, "tools/list", &Value::Null)])?;
    let tools = reply(&messages, 1)?.pointer("/result/tools").and_then(Value::as_array).ok_or("a tools list")?;
    let several = json!({ "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 20 });
    let query = json!({
        "anyOf": [{ "type": "string" }, several],
        "description": "words/question; list=phrasings"
    });
    let pointers = json!({
        "anyOf": [{ "type": "string" }, several],
        "description": "collection/path:first-last"
    });
    let size = json!({
        "type": "integer", "minimum": 0, "maximum": 1_000_000,
        "description": "max bytes (default 4000)"
    });
    assert_eq!(property(tools, "search", "query")?, query);
    assert_eq!(property(tools, "read", "pointers")?, pointers);
    assert_eq!(property(tools, "search", "size")?, size);
    assert_eq!(property(tools, "read", "size")?, size);
    let required = |tool: &str| -> Option<Value> {
        tools.iter().find(|one| at(one, "/name") == tool).and_then(|one| one.pointer("/inputSchema/required")).cloned()
    };
    assert_eq!(required("search"), Some(json!(["query"])));
    assert_eq!(required("read"), Some(json!(["pointers"])));
    assert_eq!(required("collections"), None);
    assert_eq!(required("sync"), None);
    Ok(())
}

#[test]
fn every_tool_can_be_called_and_answers_with_json_text() -> Tested {
    let held = held()?;
    let (_, synced) = run(&held.caller, &[called(1, "sync", &json!({}))])?;
    assert!(!tool_text(&synced, 1)?.0);
    let lines = [
        called(2, "collections", &json!({})),
        called(
            3,
            "search",
            &json!({ "query": ["wireguard", "authenticator"], "collections": ["alpha"], "size": 5000 }),
        ),
        called(4, "read", &json!({ "pointers": "alpha/vpn.md", "size": 5000 })),
        called(5, "read", &json!({ "pointers": "alpha/vpn.md", "outline": true })),
        called(6, "search", &json!({ "query": "wireguard", "where": "year > 2000", "compact": true })),
    ];
    let (_, messages) = run(&held.caller, &lines)?;
    let (error, text) = tool_text(&messages, 2)?;
    assert!(!error, "{text}");
    assert_eq!(parsed(text.as_bytes())?.pointer("/collections/0/documents"), Some(&json!(2)));
    let found = parsed(tool_text(&messages, 3)?.1.as_bytes())?;
    assert_eq!(found.pointer("/hits").and_then(Value::as_array).map(Vec::len), Some(2), "{found}");
    let phrasings: Vec<Option<Value>> = found
        .pointer("/hits")
        .and_then(Value::as_array)
        .map_or_default(|hits| hits.iter().map(|hit| hit.get("for").cloned()).collect());
    assert_eq!(phrasings, [Some(json!([0])), Some(json!([1]))]);
    let read = parsed(tool_text(&messages, 4)?.1.as_bytes())?;
    assert!(at(&read, "/documents/0/text").contains("wireguard"), "{read}");
    assert_eq!(at(reply(&messages, 4)?, "/result/resultType"), "complete");
    let outline = parsed(tool_text(&messages, 5)?.1.as_bytes())?;
    assert_eq!(at(&outline, "/documents/0/text"), "1-7 # VPN access\n5-7 ## Windows");
    let (filtered, refusal) = tool_text(&messages, 6)?;
    assert_eq!(
        (filtered, refusal),
        (true, "no searched collection holds the field `year` the filter names; they hold: none".to_owned())
    );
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
        called(9, "collections", &json!([])),
        called(10, "sync", &json!({ "patience_s": 5 })),
    ];
    let messages = session(&lines)?;
    let wanted = [
        (1, "there is no tool `delete`: the tools are search, read, collections and sync"),
        (2, "there is no tool `status`: the tools are search, read, collections and sync"),
        (3, "the call names no tool"),
        (
            4,
            "the search request is refused: unknown field `nope`, expected one of `query`, `where`, `collections`, \
             `size`, `compact`, `fields`, `timed`",
        ),
        (5, "`size` must be a whole number from 0 to 1000000"),
        (6, "the sync request is refused: unknown field `wait`, expected `collections`"),
        (7, "there is no collection `zeta`: the collections are alpha, beta"),
        (8, "the collections request holds the unknown key `x`: it takes no keys"),
        (9, "the collections request is not an object"),
        (10, "the sync request is refused: unknown field `patience_s`, expected `collections`"),
    ];
    for (id, text) in wanted {
        assert_eq!(tool_text(&messages, id)?, (true, text.to_owned()), "{id}");
        assert_eq!(reply(&messages, id)?.get("error"), None);
    }
    Ok(())
}

#[test]
fn a_search_that_names_a_deadline_is_refused_through_mcp_as_any_unknown_key() -> Tested {
    let messages = session(&[called(1, "search", &json!({ "query": "wireguard", "deadline_ms": 99_999_999 }))])?;
    let said = "the search request is refused: unknown field `deadline_ms`, expected one of `query`, `where`, \
                `collections`, `size`, `compact`, `fields`, `timed`";
    assert_eq!(tool_text(&messages, 1)?, (true, said.to_owned()));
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
    assert_eq!(
        unsupported.pointer("/error/data/supported"),
        Some(&json!(["2026-07-28", "2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"]))
    );
    assert_eq!(at(reply(&messages, 5)?, "/result/resultType"), "complete", "the newest version is supported");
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
    let held = held()?;
    let before =
        [json!({ "jsonrpc": "2.0", "id": "abc", "method": "ping" }).to_string(), called(2, "sync", &json!({}))];
    let (raw, messages) = run(&held.caller, &before)?;
    assert_eq!(raw.lines().count(), 2);
    assert!(messages.iter().any(|one| one.get("id") == Some(&json!("abc"))));
    let (single, read) = run(&held.caller, &[called(3, "read", &json!({ "pointers": "alpha/vpn.md" }))])?;
    let (_, text) = tool_text(&read, 3)?;
    assert!(text.contains("wireguard") && text.contains("\\n"), "{text}");
    assert_eq!(single.lines().count(), 1, "the newlines of a document are escaped inside its message");
    assert!(!single.contains('\r'), "no carriage returns inside a message");
    Ok(())
}

#[test]
fn at_the_end_of_input_the_calls_still_in_flight_are_answered_before_it_returns() -> Tested {
    let lines: Vec<String> = (1..=8).map(|id| called(id, "sync", &json!({}))).collect();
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
fn a_tool_called_without_arguments_runs_with_none() -> Tested {
    let call = message(1, "tools/call", &json!({ "name": "collections" }));
    let messages = session(&[call])?;
    let (error, text) = tool_text(&messages, 1)?;
    assert!(!error, "{text}");
    assert_eq!(parsed(text.as_bytes())?.pointer("/collections/0/name"), Some(&json!("alpha")));
    Ok(())
}

#[test]
fn a_seventeenth_call_in_flight_is_refused_at_once_while_the_sixteen_before_it_are_answered() -> Tested {
    let routes = vec![Route { path: "/v1/sync", status: 200, body: "{\"synced\": []}".to_owned() }];
    let slow = Fixed::slow(routes, SLOW)?;
    let rig = Rig::new()?;
    let mut config = rig.notes()?;
    let remote =
        Remote { address: slow.address, token: Secret::new("t"), collection: "docs".to_owned(), certificate: None };
    config.collections.insert("far".to_owned(), Origin::Remote(remote));
    rig.home.write(&config)?;
    let engines = Engines::new();
    let caller = Arc::new(caller(&rig.home, &engines));
    let lines: Vec<String> =
        (1..=MOST_FLIGHT + 1).map(|id| called(id, "sync", &json!({ "collections": ["far"] }))).collect();
    let (_, messages) = run(&caller, &lines)?;
    assert_eq!(messages.len(), 17);
    let refused: Vec<u64> = (1..=17)
        .filter(|id| {
            tool_text(&messages, *id)
                .is_ok_and(|(error, text)| error && text == "too many calls at once: wait for an answer first")
        })
        .collect();
    assert_eq!(refused, [17], "the calls are taken in order, so the last one is refused");
    for id in 1..=16 {
        assert!(!tool_text(&messages, id)?.0, "{id}");
    }
    Ok(())
}
