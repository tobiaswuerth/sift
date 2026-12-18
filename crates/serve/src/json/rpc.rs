use serde_json::{Map, Value, json};

use crate::call::Call;
use crate::json::calls::from;

const LATEST: &str = "2026-07-28";
const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const SEARCH_SAID: &str = "Find the spans of the indexed documents that answer a query, by exact words and by meaning together. Write words or a question: passages holding more of the words, and rarer ones, rank higher; \"quoted words\" must occur in that order; prefix* finds words that start so; -word leaves out what holds it. `absent` names query words no passage holds, with the nearest indexed word. Give several phrasings as a list: each gets its share, and a span found by several names them in `for`. Hits come best first, one per document before any second; what does not fit `size` is listed as pointers in `omitted`. `partial` says what the answer lacks. Answer: {\"hits\":[{\"at\":\"notes/it/vpn.md:41-67\",\"under\":\"VPN access > Windows\",\"text\":\"...\"}],\"omitted\":{\"size\":[\"notes/it/mfa.md:5-22\"],\"more\":3},\"partial\":null}";
const READ_SAID: &str = "Read documents by pointer: exactly the lines asked for, up to 20 pointers a call. A pointer is collection/path:first-last as hits give it, or collection/path for the whole document. `outline` gives its headings with their line ranges; `find` only the lines holding a text, numbered. Past `size` it stops at a line and gives the rest as a pointer in `rest`. Answer: {\"documents\":[{\"at\":\"notes/it/vpn.md:41-67\",\"text\":\"...\",\"rest\":null}],\"omitted\":[],\"failed\":[]}";
const COLLECTIONS_SAID: &str = "List the collections: their source, documents, passages, how many passages are encoded for meaning, and whether a sync runs. Answer: {\"collections\":[{\"name\":\"notes\",\"source\":\"D:/notes\",\"documents\":812,\"passages\":5210,\"encoded\":5210,\"syncing\":null}]}";
const SYNC_SAID: &str = "Bring collections in line with their sources after files changed: new and changed files are found by their words at once, by meaning once encoded. Waits for the words by default (`wait`: words, meaning or nothing) and reports what changed. Answer: {\"synced\":[{\"name\":\"notes\",\"state\":\"encoding\",\"added\":2,\"changed\":1,\"removed\":0,\"failed\":[]}]}";
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const INSTRUCTIONS: &str = "Search and read the owner's indexed documents. `search` locates spans by exact words and by \
meaning together and cites them as collection/path:first-last; `read` returns exactly those lines. Search before \
answering from memory; give several phrasings at once; cite pointers.";

#[derive(Clone)]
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
    Invalid(Id, String),
}

pub(crate) fn incoming(line: &str) -> Incoming {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Incoming::Garbled("the line is not JSON".to_owned());
    };
    if value.is_array() {
        return Incoming::Invalid(Id(Value::Null), "batches are not taken: send one message a line".to_owned());
    }
    // An invalid request is answered with its id where one can be read, else with none.
    let readable = value.get("id").filter(|id| id.is_string() || id.is_number()).cloned().map(Id);
    let named = || readable.clone().unwrap_or(Id(Value::Null));
    if value.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Incoming::Invalid(named(), "`jsonrpc` must be \"2.0\"".to_owned());
    }
    let Some(method) = value.get("method").and_then(Value::as_str) else {
        // A response to a request of ours (there are none) is let be; anything else is no message at all.
        let response = value.get("id").is_some() && (value.get("result").is_some() || value.get("error").is_some());
        return if response { Incoming::Quiet } else { Incoming::Invalid(named(), "no method".to_owned()) };
    };
    if value.get("id").is_none() {
        return Incoming::Quiet;
    }
    let Some(id) = readable else {
        return Incoming::Invalid(Id(Value::Null), "the id is neither a string nor a number".to_owned());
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
        Incoming::Invalid(id, reason) => Some(failure(id, -32_600, &format!("Invalid Request: {reason}"), None)),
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
    let collections = json!({ "type": "array", "items": { "type": "string" }, "description": "only these collections (default: all)" });
    let searched = json!({
        "query": one_or_more("words or a question; a list for several phrasings"),
        "where": { "type": "string", "description": "only documents whose fields (front matter, record keys) pass, e.g. year >= 2024 and tags = \"ml\"; =, !=, <, <=, >, >=, and, or, not, (), * in values" },
        "collections": collections,
        "size": size(),
    });
    let read = json!({
        "pointers": one_or_more("pointers from hits, as collection/path:first-last"),
        "outline": { "type": "boolean", "description": "the headings instead, each with the lines its section spans" },
        "find": { "type": "string", "description": "only the lines that hold this text, case and accents ignored" },
        "size": size(),
    });
    let synced = json!({ "collections": collections, "wait": { "enum": ["words", "meaning", "nothing"] } });
    json!([
        tool(("search", "Search documents", SEARCH_SAID), &searched, &["query"], true),
        tool(("read", "Read lines", READ_SAID), &read, &["pointers"], true),
        tool(("collections", "List collections", COLLECTIONS_SAID), &json!({}), &[], true),
        tool(("sync", "Sync collections", SYNC_SAID), &synced, &[], false),
    ])
}

fn tool((name, title, description): (&str, &str, &str), properties: &Value, required: &[&str], reading: bool) -> Value {
    let mut schema = json!({ "type": "object", "properties": properties, "additionalProperties": false });
    if let Some(schema) = schema.as_object_mut().filter(|_| !required.is_empty()) {
        schema.insert("required".to_owned(), json!(required));
    }
    let hints = if reading {
        json!({ "readOnlyHint": true, "openWorldHint": false })
    } else {
        json!({ "readOnlyHint": false, "idempotentHint": true, "openWorldHint": false })
    };
    json!({ "name": name, "title": title, "description": description, "inputSchema": schema, "annotations": hints })
}

fn one_or_more(described: &str) -> Value {
    let several = json!({ "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 20 });
    json!({ "anyOf": [{ "type": "string" }, several], "description": described })
}

fn size() -> Value {
    json!({ "type": "integer", "minimum": 0, "maximum": 1_000_000, "description": "the most characters the answer holds (default 4000)" })
}
