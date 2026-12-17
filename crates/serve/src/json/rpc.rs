use serde_json::{Map, Value, json};

use crate::call::Call;
use crate::json::calls::from;

const LATEST: &str = "2026-07-28";
const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const INSTRUCTIONS: &str = "Search and read the owner's indexed documents. `search` locates spans by exact words and by \
meaning together and cites them as collection/path:first-last; `read` returns exactly those lines. Search before \
answering from memory; give several phrasings at once; cite pointers.";

pub(crate) struct Id(Value);

pub(crate) enum Incoming {
    Initialize(Id, String),
    Discover(Id),
    Tools(Id),
    Called(Id, Result<Call, String>),
    Ping(Id),
    Unknown(Id, String),
    Unsupported(Id, String),
    Quiet,
    Garbled(String),
}

pub(crate) fn incoming(line: &str) -> Incoming {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Incoming::Garbled("the line is not JSON".to_owned());
    };
    let Some(method) = value.get("method").and_then(Value::as_str) else {
        return if value.get("id").is_some() { Incoming::Quiet } else { Incoming::Garbled("no method".to_owned()) };
    };
    let Some(id) = value.get("id").filter(|id| id.is_string() || id.is_number()).cloned().map(Id) else {
        return Incoming::Quiet;
    };
    let params = value.get("params").cloned().unwrap_or(Value::Null);
    let asked = params.pointer("/_meta").and_then(|meta| meta.get(VERSION_KEY)).and_then(Value::as_str);
    if let Some(asked) = asked.filter(|asked| *asked != LATEST && !LEGACY.contains(asked)) {
        return Incoming::Unsupported(id, asked.to_owned());
    }
    match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or_default();
            let agreed = if LEGACY.contains(&asked) { asked } else { LEGACY[0] };
            Incoming::Initialize(id, agreed.to_owned())
        }
        "server/discover" => Incoming::Discover(id),
        "tools/list" => Incoming::Tools(id),
        "tools/call" => Incoming::Called(id, called(&params)),
        "ping" => Incoming::Ping(id),
        other => Incoming::Unknown(id, other.to_owned()),
    }
}

fn called(params: &Value) -> Result<Call, String> {
    let name = params.get("name").and_then(Value::as_str).ok_or("the call names no tool")?;
    let mut arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    if name == "search"
        && let Some(object) = arguments.as_object_mut()
    {
        object.remove("deadline_ms");
    }
    match name {
        "search" | "read" | "collections" | "sync" => from(name, &arguments),
        other => Err(format!("there is no tool `{other}`: the tools are search, read, collections and sync")),
    }
}

fn line(id: &Id, result: &Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id.0, "result": result }).to_string()
}

fn failure(id: &Id, code: i64, message: &str, data: Option<Value>) -> String {
    let mut error = Map::new();
    error.insert("code".to_owned(), json!(code));
    error.insert("message".to_owned(), json!(message));
    if let Some(data) = data {
        error.insert("data".to_owned(), data);
    }
    json!({ "jsonrpc": "2.0", "id": id.0, "error": error }).to_string()
}

fn server() -> Value {
    json!({ "name": "sift", "version": env!("CARGO_PKG_VERSION") })
}

pub(crate) fn answer(incoming: &Incoming) -> Option<String> {
    match incoming {
        Incoming::Initialize(id, version) => Some(line(
            id,
            &json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": server(),
                "instructions": INSTRUCTIONS,
            }),
        )),
        Incoming::Discover(id) => Some(line(
            id,
            &json!({
                "resultType": "complete",
                "supportedVersions": [LATEST, LEGACY[0], LEGACY[1], LEGACY[2], LEGACY[3]],
                "capabilities": { "tools": {} },
                "_meta": { "io.modelcontextprotocol/serverInfo": server() },
                "instructions": INSTRUCTIONS,
                "ttlMs": 3_600_000,
                "cacheScope": "public",
            }),
        )),
        Incoming::Tools(id) => Some(line(
            id,
            &json!({ "resultType": "complete", "tools": tools(), "ttlMs": 3_600_000, "cacheScope": "public" }),
        )),
        Incoming::Ping(id) => Some(line(id, &json!({}))),
        Incoming::Unknown(id, method) => Some(failure(id, -32_601, &format!("Method not found: {method}"), None)),
        Incoming::Unsupported(id, asked) => {
            let supported =
                json!({ "supported": [LATEST, LEGACY[0], LEGACY[1], LEGACY[2], LEGACY[3]], "requested": asked });
            Some(failure(id, -32_022, "Unsupported protocol version", Some(supported)))
        }
        Incoming::Garbled(reason) => Some(failure(&Id(Value::Null), -32_700, &format!("Parse error: {reason}"), None)),
        Incoming::Called(..) | Incoming::Quiet => None,
    }
}

pub(crate) fn tool_answer(id: &Id, answered: Result<Vec<u8>, String>) -> String {
    let (text, error) = match answered {
        Ok(body) => (String::from_utf8_lossy(&body).into_owned(), false),
        Err(reason) => (reason, true),
    };
    line(id, &json!({ "resultType": "complete", "content": [{ "type": "text", "text": text }], "isError": error }))
}

fn tools() -> Value {
    json!([search_tool(), read_tool(), collections_tool(), sync_tool()])
}

fn search_tool() -> Value {
    json!({
        "name": "search",
        "title": "Search documents",
        "description": "Find the spans of the indexed documents that answer a query, by exact words and by meaning together. Write words or a question; -word leaves out what holds it. Give several phrasings as a list: each gets its share, and a span found by several names them in `for`. Hits come best first, one per document before any second; what does not fit `size` is listed as pointers in `omitted`. `partial` says what the answer lacks. Answer: {\"hits\":[{\"at\":\"notes/it/vpn.md:41-67\",\"under\":\"VPN access > Windows\",\"text\":\"...\"}],\"omitted\":{\"size\":[\"notes/it/mfa.md:5-22\"],\"more\":3},\"partial\":null}",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": { "anyOf": [{ "type": "string" }, { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 20 }], "description": "words or a question; a list for several phrasings" },
                "collections": { "type": "array", "items": { "type": "string" }, "description": "search only these (default: all)" },
                "size": { "type": "integer", "minimum": 0, "maximum": 1_000_000, "description": "the most characters the answer holds (default 4000)" }
            },
            "required": ["query"],
            "additionalProperties": false
        },
        "annotations": { "readOnlyHint": true, "openWorldHint": false }
    })
}

fn read_tool() -> Value {
    json!({
        "name": "read",
        "title": "Read lines",
        "description": "Read documents by pointer: exactly the lines asked for, up to 20 pointers a call. A pointer is collection/path:first-last as hits give it, or collection/path for the whole document. Past `size` it stops at a line and gives the rest as a pointer in `rest`. Answer: {\"documents\":[{\"at\":\"notes/it/vpn.md:41-67\",\"text\":\"...\",\"rest\":null}],\"omitted\":[],\"failed\":[]}",
        "inputSchema": {
            "type": "object",
            "properties": {
                "pointers": { "anyOf": [{ "type": "string" }, { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 20 }] },
                "size": { "type": "integer", "minimum": 0, "maximum": 1_000_000, "description": "the most characters the answer holds (default 4000)" }
            },
            "required": ["pointers"],
            "additionalProperties": false
        },
        "annotations": { "readOnlyHint": true, "openWorldHint": false }
    })
}

fn collections_tool() -> Value {
    json!({
        "name": "collections",
        "title": "List collections",
        "description": "List the collections: their source, documents, passages, how many passages are encoded for meaning, and whether a sync runs. Answer: {\"collections\":[{\"name\":\"notes\",\"source\":\"D:/notes\",\"documents\":812,\"passages\":5210,\"encoded\":5210,\"syncing\":null}]}",
        "inputSchema": { "type": "object", "additionalProperties": false },
        "annotations": { "readOnlyHint": true, "openWorldHint": false }
    })
}

fn sync_tool() -> Value {
    json!({
        "name": "sync",
        "title": "Sync collections",
        "description": "Bring collections in line with their sources after files changed: new and changed files are found by their words at once, by meaning once encoded. Waits for the words by default (`wait`: words, meaning or nothing) and reports what changed. Answer: {\"synced\":[{\"name\":\"notes\",\"state\":\"encoding\",\"added\":2,\"changed\":1,\"removed\":0,\"failed\":[]}]}",
        "inputSchema": {
            "type": "object",
            "properties": {
                "collections": { "type": "array", "items": { "type": "string" } },
                "wait": { "enum": ["words", "meaning", "nothing"] }
            },
            "additionalProperties": false
        },
        "annotations": { "readOnlyHint": false, "idempotentHint": true, "openWorldHint": false }
    })
}
