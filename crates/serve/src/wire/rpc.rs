use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value, json};
use sift_engine::call::Call;
use sift_engine::fault::Fault;
use sift_engine::reply::Reply;

use crate::wire::replies::text;
use crate::wire::requests;
use crate::wire::tools::{INSTRUCTIONS, tools};

const LATEST: &str = "2026-07-28";
const EARLIER: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const RPC_VERSION: &str = "2.0";
const PARSE_ERROR: i64 = -32_700;
const INVALID_REQUEST: i64 = -32_600;
const UNKNOWN_METHOD: i64 = -32_601;
const UNSUPPORTED_VERSION: i64 = -32_022;
const CACHE_MS: u64 = 3_600_000;

#[derive(Clone)]
pub(crate) struct Id(Value);

fn present<'de, D: Deserializer<'de>>(given: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(given).map(Some)
}

fn wanted(place: &str, kind: &str) -> Fault {
    Fault::Misasked(format!("`{place}` must be {kind}"))
}

fn object(given: Option<Value>, place: &str) -> Result<Map<String, Value>, Fault> {
    match given {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(fields)) => Ok(fields),
        Some(Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_)) => Err(wanted(place, "an object")),
    }
}

fn said(fields: &mut Map<String, Value>, key: &str) -> Result<Option<String>, Fault> {
    match fields.remove(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_)) => Err(wanted(key, "a text")),
    }
}

struct Params {
    protocol_version: Option<String>,
    name: Option<String>,
    arguments: Option<Value>,
    version: Option<String>,
}

impl Params {
    fn read(given: Option<Value>) -> Result<Self, Fault> {
        let mut fields = object(given, "params")?;
        let mut meta = object(fields.remove("_meta"), "_meta")?;
        Ok(Self {
            protocol_version: said(&mut fields, "protocolVersion")?,
            name: said(&mut fields, "name")?,
            arguments: fields.remove("arguments").filter(|arguments| !arguments.is_null()),
            version: said(&mut meta, "io.modelcontextprotocol/protocolVersion")?,
        })
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Envelope {
    jsonrpc: Option<String>,
    #[serde(deserialize_with = "present")]
    id: Option<Value>,
    method: Option<String>,
    params: Option<Value>,
    #[serde(deserialize_with = "present")]
    result: Option<Value>,
    #[serde(deserialize_with = "present")]
    error: Option<Value>,
}

struct RpcRequest {
    id: Id,
    method: String,
    params: Params,
}

pub(crate) enum Incoming {
    Initialize { id: Id, version: String },
    Discover(Id),
    Tools(Id),
    Called { id: Id, call: Result<Call, Fault> },
    Ping(Id),
    Unknown { id: Id, method: String },
    Unsupported { id: Id, asked: String },
    Quiet,
    Garbled(String),
    Invalid { id: Id, reason: String },
}

fn invalid(id: Option<&Value>, reason: &str) -> Incoming {
    let readable = id.filter(|id| id.is_string() || id.is_number()).cloned().unwrap_or(Value::Null);
    Incoming::Invalid { id: Id(readable), reason: reason.to_owned() }
}

fn requested(envelope: Envelope) -> Result<RpcRequest, Box<Incoming>> {
    if envelope.jsonrpc.as_deref() != Some(RPC_VERSION) {
        return Err(Box::new(invalid(envelope.id.as_ref(), "`jsonrpc` must be \"2.0\"")));
    }
    let Some(method) = envelope.method else {
        let response = envelope.id.is_some() && (envelope.result.is_some() || envelope.error.is_some());
        return Err(Box::new(if response { Incoming::Quiet } else { invalid(envelope.id.as_ref(), "no method") }));
    };
    let Some(id) = envelope.id else { return Err(Box::new(Incoming::Quiet)) };
    if !(id.is_string() || id.is_number()) {
        return Err(Box::new(invalid(None, "the id is neither a string nor a number")));
    }
    let params = Params::read(envelope.params).map_err(|fault| Box::new(invalid(Some(&id), &fault.to_string())))?;
    Ok(RpcRequest { id: Id(id), method, params })
}

fn routed(request: RpcRequest) -> Incoming {
    let RpcRequest { id, method, params } = request;
    let unknown = |asked: &&String| *asked != LATEST && !EARLIER.contains(&asked.as_str());
    if let Some(asked) = params.version.as_ref().filter(unknown) {
        return Incoming::Unsupported { id, asked: asked.clone() };
    }
    match method.as_str() {
        "initialize" => {
            let asked = params.protocol_version.unwrap_or_default();
            let agreed =
                std::iter::once(&LATEST).chain(EARLIER.iter()).find(|known| **known == asked).unwrap_or(&EARLIER[0]);
            Incoming::Initialize { id, version: (*agreed).to_owned() }
        }
        "server/discover" => Incoming::Discover(id),
        "tools/list" => Incoming::Tools(id),
        "tools/call" => Incoming::Called { id, call: tool_call(params) },
        "ping" => Incoming::Ping(id),
        _ => Incoming::Unknown { id, method },
    }
}

pub(crate) fn incoming(line: &str) -> Incoming {
    let value = match serde_json::from_str::<Value>(line) {
        Ok(value) => value,
        Err(error) => return Incoming::Garbled(format!("the line is not JSON: {error}")),
    };
    if value.is_array() {
        return invalid(None, "batches are not taken: send one message a line");
    }
    let id = value.get("id").cloned();
    match serde_json::from_value::<Envelope>(value) {
        Ok(envelope) => requested(envelope).map_or_else(|refused| *refused, routed),
        Err(error) => invalid(id.as_ref(), &error.to_string()),
    }
}

fn tool_call(params: Params) -> Result<Call, Fault> {
    let name = params.name.ok_or_else(|| Fault::Misasked("the call names no tool".to_owned()))?;
    let mut arguments = params.arguments.unwrap_or_else(|| json!({}));
    if name == "search"
        && let Some(object) = arguments.as_object_mut()
    {
        object.remove("deadline_ms");
    }
    match name.as_str() {
        "search" | "read" | "collections" | "sync" => requests::called(&name, arguments),
        other => Err(Fault::Misasked(format!(
            "there is no tool `{other}`: the tools are search, read, collections and sync"
        ))),
    }
}

#[derive(Serialize)]
struct RpcAnswer<'a> {
    jsonrpc: &'static str,
    id: &'a Value,
    result: Value,
}

#[derive(Serialize)]
struct RpcError {
    code: i64,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<Value>,
}

#[derive(Serialize)]
struct RpcFailure<'a> {
    jsonrpc: &'static str,
    id: &'a Value,
    error: RpcError,
}

#[derive(Serialize)]
struct ToolContent {
    #[serde(rename = "type")]
    kind: &'static str,
    text: String,
}

#[derive(Serialize)]
struct ToolResult {
    #[serde(rename = "resultType")]
    result_type: &'static str,
    content: Vec<ToolContent>,
    #[serde(rename = "isError")]
    is_error: bool,
}

fn line(id: &Id, result: Value) -> String {
    json!(RpcAnswer { jsonrpc: RPC_VERSION, id: &id.0, result }).to_string()
}

fn failure(id: &Id, code: i64, message: String, data: Option<Value>) -> String {
    json!(RpcFailure { jsonrpc: RPC_VERSION, id: &id.0, error: RpcError { code, message, data } }).to_string()
}

fn server() -> Value {
    json!({ "name": "sift", "version": env!("CARGO_PKG_VERSION") })
}

fn supported() -> Value {
    std::iter::once(LATEST).chain(EARLIER).collect()
}

fn initialized(version: &str) -> Value {
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": server(),
        "instructions": INSTRUCTIONS,
    })
}

fn discovered() -> Value {
    json!({
        "resultType": "complete",
        "supportedVersions": supported(),
        "capabilities": { "tools": {} },
        "_meta": { "io.modelcontextprotocol/serverInfo": server() },
        "instructions": INSTRUCTIONS,
        "ttlMs": CACHE_MS,
        "cacheScope": "public",
    })
}

pub(crate) fn answer(incoming: &Incoming) -> Option<String> {
    match incoming {
        Incoming::Initialize { id, version } => Some(line(id, initialized(version))),
        Incoming::Discover(id) => Some(line(id, discovered())),
        Incoming::Tools(id) => Some(line(
            id,
            json!({ "resultType": "complete", "tools": tools(), "ttlMs": CACHE_MS, "cacheScope": "public" }),
        )),
        Incoming::Ping(id) => Some(line(id, json!({}))),
        Incoming::Unknown { id, method } => {
            Some(failure(id, UNKNOWN_METHOD, format!("Method not found: {method}"), None))
        }
        Incoming::Unsupported { id, asked } => {
            let data = json!({ "supported": supported(), "requested": asked });
            Some(failure(id, UNSUPPORTED_VERSION, "Unsupported protocol version".to_owned(), Some(data)))
        }
        Incoming::Garbled(reason) => {
            Some(failure(&Id(Value::Null), PARSE_ERROR, format!("Parse error: {reason}"), None))
        }
        Incoming::Invalid { id, reason } => {
            Some(failure(id, INVALID_REQUEST, format!("Invalid Request: {reason}"), None))
        }
        Incoming::Called { .. } | Incoming::Quiet => None,
    }
}

pub(crate) fn tool_answer(id: &Id, answered: &Result<Reply, Fault>) -> String {
    let (said, is_error) = match answered {
        Ok(reply) => (text(reply), false),
        Err(fault) => (fault.to_string(), true),
    };
    let result =
        ToolResult { result_type: "complete", content: vec![ToolContent { kind: "text", text: said }], is_error };
    line(id, json!(result))
}
