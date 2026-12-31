use std::io::Cursor;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use sift_core::num::{far, wide};
use sift_serve::client::Caller;
use sift_serve::mcp::{MCP_DRAIN, serve};
use sift_testkit::seeded::Seeded;
use sift_testkit::wire::Shared;

use crate::raw::{answer, head, talked};
use crate::rig::{Engines, Hosted, Rig, Tested, at, caller, json as parsed};

const SEED: u64 = 0x5eed_0004;
const REQUESTS: u64 = 160;
const LINES: u64 = 240;
const MOST_DEPTH: u64 = 100_000;
const MOST_BYTES: u64 = 300;
const ANSWERED: [u16; 2] = [200, 400];

fn scattered(rng: &mut Seeded) -> Vec<u8> {
    let count = far(rng.below(MOST_BYTES));
    rng.bytes(count)
}

fn phrase(rng: &mut Seeded) -> String {
    let count = 1_u64.saturating_add(rng.below(4));
    rng.words(count)
}

fn nested(rng: &mut Seeded, depth: u64) -> Value {
    let kind = if depth == 0 { rng.below(5) } else { rng.below(8) };
    match kind {
        0 => Value::Null,
        1 => Value::Bool(rng.below(2) == 0),
        2 => json!(rng.draw()),
        3 => json!(u32::try_from(rng.below(1_000_000)).map_or(0.0, f64::from) * -1.5e300),
        4 => Value::String(phrase(rng)),
        5 | 6 => Value::Array((0..rng.below(4)).map(|_| nested(rng, depth.saturating_sub(1))).collect()),
        _ => {
            let mut map = Map::new();
            for _ in 0..rng.below(4) {
                map.insert(rng.word().to_owned(), nested(rng, depth.saturating_sub(1)));
            }
            Value::Object(map)
        }
    }
}

fn fields_of(rng: &mut Seeded) -> Map<String, Value> {
    let known = [
        "query",
        "where",
        "collections",
        "size",
        "compact",
        "fields",
        "deadline_ms",
        "pointers",
        "outline",
        "find",
        "wait",
        "patience_s",
    ];
    let mut map = Map::new();
    for _ in 0..rng.below(5) {
        let name =
            if rng.below(4) == 0 { rng.word() } else { known.get(far(rng.below(12))).copied().unwrap_or("query") };
        map.insert(name.to_owned(), nested(rng, 2));
    }
    map
}

fn hostile_body(rng: &mut Seeded) -> Vec<u8> {
    match rng.below(8) {
        0 => scattered(rng),
        1 => "[".repeat(far(rng.below(MOST_DEPTH).saturating_add(1))).into_bytes(),
        2 => Value::Object(fields_of(rng)).to_string().into_bytes(),
        3 => {
            let whole = json!({ "query": rng.words(6), "size": rng.below(5_000) }).to_string();
            whole.get(..far(rng.below(wide(whole.len())))).unwrap_or_default().as_bytes().to_vec()
        }
        4 => {
            let phrasings: Vec<String> = (0..rng.below(40)).map(|_| rng.words(2)).collect();
            json!({ "query": phrasings }).to_string().into_bytes()
        }
        5 => json!({ "query": "\u{0}\u{202e}\u{1f980}\"\\\n" }).to_string().into_bytes(),
        6 => json!({ "pointers": rng.words(3), "find": rng.words(1) }).to_string().into_bytes(),
        _ => Vec::new(),
    }
}

fn hostile_answer(rng: &mut Seeded) -> String {
    let said = match rng.below(5) {
        0 => rng.word().to_owned(),
        1 => rng.below(u64::MAX).to_string(),
        2 => rng.below(90_000).to_string(),
        3 => format!("-{}", rng.below(9)),
        _ => rng.words(3),
    };
    format!("Content-Length: 0\r\nsift-answer: {said}\r\n")
}

fn hostile_request(rng: &mut Seeded, token: &str) -> (Vec<u8>, bool) {
    if rng.below(5) == 0 {
        let garbage = scattered(rng);
        return (garbage, false);
    }
    if rng.below(6) == 0 {
        return (head("POST /v1/sync HTTP/1.1", token, &hostile_answer(rng)).into_bytes(), true);
    }
    let calls = ["search", "read", "collections", "sync", "load", "status", "stop", "nope"];
    let path = match rng.below(4) {
        0 => format!("/{}/{}", rng.word(), rng.word()),
        _ => format!("/v1/{}", calls.get(far(rng.below(8))).copied().unwrap_or("status")),
    };
    let body = hostile_body(rng);
    let bearer = if rng.below(6) == 0 { rng.word().to_owned() } else { token.to_owned() };
    let fields = format!("Content-Length: {}\r\nX-{}: {}\r\n", body.len(), rng.word(), rng.words(3));
    let mut raw = head(&format!("POST {path} HTTP/1.1"), &bearer, &fields).into_bytes();
    raw.extend(body);
    (raw, true)
}

#[test]
fn hostile_requests_are_refused() -> Tested {
    let hosted = Hosted::new()?;
    let mut rng = Seeded::new(SEED);
    for case in 0..REQUESTS {
        let (raw, framed) = hostile_request(&mut rng, &hosted.token);
        let got = talked(&hosted.address, &raw)?;
        let response = answer(&got);
        let refused = if got.is_empty() || response.body.is_empty() {
            None
        } else {
            Some(at(&parsed(&response.body)?, "/error"))
        };
        if framed {
            assert!(
                ANSWERED.contains(&response.status) || refused.as_ref().is_some_and(|said| !said.is_empty()),
                "request {case}: {got:?}"
            );
        }
        if response.status >= 400 && !response.body.is_empty() {
            assert_ne!(refused.unwrap_or_default(), "", "request {case} was refused without a word");
        }
    }
    assert_eq!(hosted.value("/v1/status", "{}")?.0, 200, "the door still answers");
    Ok(())
}

fn hostile_line(rng: &mut Seeded) -> String {
    let tools = ["search", "read", "collections", "sync", "nope"];
    let methods =
        ["initialize", "ping", "tools/list", "tools/call", "server/discover", "resources/list", "notifications/x"];
    match rng.below(6) {
        0 => String::from_utf8_lossy(&scattered(rng)).into_owned(),
        1 => nested(rng, 3).to_string(),
        2 => "[".repeat(far(rng.below(MOST_DEPTH).saturating_add(1))),
        3 => {
            let tool = tools.get(far(rng.below(5))).copied().unwrap_or("search");
            let params = json!({ "name": tool, "arguments": Value::Object(fields_of(rng)) });
            json!({ "jsonrpc": "2.0", "id": rng.below(1_000), "method": "tools/call", "params": params }).to_string()
        }
        _ => {
            let method = methods.get(far(rng.below(7))).copied().unwrap_or("ping");
            let id = if rng.below(3) == 0 { nested(rng, 1) } else { json!(rng.below(1_000)) };
            let jsonrpc = if rng.below(8) == 0 { json!(rng.word()) } else { json!("2.0") };
            json!({ "jsonrpc": jsonrpc, "id": id, "method": method, "params": nested(rng, 2) }).to_string()
        }
    }
}

fn caller_over(rig: &Rig, engines: &Arc<Engines>) -> Arc<Caller> {
    Arc::new(caller(&rig.home, engines))
}

#[test]
fn hostile_mcp_lines_are_refused() -> Tested {
    let rig = Rig::seeded()?;
    let engines = Engines::new();
    let caller = caller_over(&rig, &engines);
    let mut rng = Seeded::new(SEED);
    let lines: Vec<String> = (0..LINES).map(|_| hostile_line(&mut rng)).collect();
    let out = Shared::default();
    let mut input = Cursor::new(lines.join("\n").into_bytes());
    serve(&caller, &mut input, Box::new(out.clone()), MCP_DRAIN)?;
    let answers: Vec<Value> = out.text().lines().map(serde_json::from_str).collect::<Result<_, _>>()?;
    let sent = lines.join("\n").lines().count();
    assert!(answers.len() <= sent, "{} answers to {sent} lines", answers.len());
    for each in &answers {
        assert_eq!(at(each, "/jsonrpc"), "2.0", "{each}");
        let said =
            if each.get("error").is_some() { at(each, "/error/message") } else { at(each, "/result/content/0/text") };
        let plain = each.pointer("/result/tools").is_some()
            || each.pointer("/result/protocolVersion").is_some()
            || each.pointer("/result/supportedVersions").is_some()
            || each.get("result") == Some(&json!({}));
        assert!(plain || !said.is_empty(), "an answer without a word: {each}");
    }
    Ok(())
}
