use std::io::{self, BufReader, Cursor, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use sift_core::time::{Clock, Moment};
use sift_engine::door::DOOR;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_serve::client::{Caller, EngineStart};
use sift_serve::mcp::{MCP_DRAIN, serve};
use sift_testkit::clock::until;
use sift_testkit::latch::Latch;
use sift_testkit::listen::Acceptor;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;
use sift_testkit::wire::Shared;

use crate::mcp::{called, message, tool_text};
use crate::rig::{MARK, Rig, Tested, at, door_text};

const MOST_WAIT: Duration = Duration::from_secs(20);
const MOST_FLIGHT: u64 = 16;
const MOST_RUNNING: u64 = 64;
const BEATS: u64 = 3;
const SEED: u64 = 0x5eed_0011;
const HOSTILE_LINES: u64 = 300;
const MOST_HELD: u64 = 10;
const PROGRESS: &str = "notifications/progress";

#[derive(Default)]
struct Hold {
    entered: Latch,
    released: Latch,
    read: Latch,
}

struct Beats {
    hold: Arc<Hold>,
    before_release: u64,
    rested: AtomicU64,
    over: Latch,
}

impl Clock for Beats {
    fn now(&self) -> Moment {
        Moment::default()
    }

    fn rest(&self, _span: Duration) {
        let beat = self.rested.fetch_add(1, Ordering::SeqCst).saturating_add(1);
        assert!(!self.hold.entered.closed_after(MOST_WAIT), "no call got under way");
        assert!(!self.hold.read.closed_after(MOST_WAIT), "the input was never read to its end");
        if beat > self.before_release {
            self.hold.released.release();
            assert!(!self.over.closed_after(MOST_WAIT), "the test never ended");
        }
    }
}

struct Door {
    rig: Rig,
    beats: Arc<Beats>,
    hold: Arc<Hold>,
    caller: Arc<Caller>,
}

struct AtEnd<Then: Fn()>(Then);

impl<Then: Fn()> Read for AtEnd<Then> {
    fn read(&mut self, _into: &mut [u8]) -> io::Result<usize> {
        (self.0)();
        Ok(0)
    }
}

fn starter(hold: &Arc<Hold>) -> EngineStart {
    let hold = Arc::clone(hold);
    Arc::new(move |_: &Home| {
        hold.entered.release();
        assert!(!hold.released.closed_after(MOST_WAIT), "the call was never released");
        Err(Fault::Failed("held".to_owned()))
    })
}

impl Door {
    fn beating(before_release: u64) -> Result<Self, Box<dyn std::error::Error>> {
        let door = Self::beating_once_read(before_release)?;
        door.hold.read.release();
        Ok(door)
    }

    fn beating_once_read(before_release: u64) -> Result<Self, Box<dyn std::error::Error>> {
        let rig = Rig::seeded()?;
        let hold = Arc::new(Hold::default());
        let (rested, over) = (AtomicU64::new(0), Latch::default());
        let beats = Arc::new(Beats { hold: Arc::clone(&hold), before_release, rested, over });
        let clock: Arc<dyn Clock> = Arc::<Beats>::clone(&beats);
        let home = Home::new(&rig.home.folder, Arc::<Memory>::clone(&rig.files), clock);
        let caller = Arc::new(Caller::new(home, starter(&hold)));
        Ok(Self { rig, beats, hold, caller })
    }

    fn fed(&self, lines: &[String], at_end: impl Fn()) -> io::Result<Vec<Value>> {
        let out = Shared::default();
        self.written(lines, at_end, Box::new(out.clone()))?;
        out.text().lines().map(serde_json::from_str).collect::<Result<_, _>>().map_err(io::Error::from)
    }

    fn written(&self, lines: &[String], at_end: impl Fn(), out: Box<dyn Write + Send>) -> io::Result<()> {
        let text = format!("{}\n", lines.join("\n"));
        let mut input = BufReader::new(Cursor::new(text.into_bytes()).chain(AtEnd(at_end)));
        serve(&self.caller, &mut input, out, MCP_DRAIN)
    }

    fn released(&self, lines: &[String]) -> io::Result<Vec<Value>> {
        self.fed(lines, || self.hold.released.release())
    }

    fn settled(&self) {
        self.beats.over.release();
        self.hold.released.release();
        until(|| Arc::strong_count(&self.caller) == 1);
    }
}

fn tokened(id: u64, tool: &str, token: &Value) -> String {
    let arguments = if tool == "search" { json!({ "query": "wireguard" }) } else { json!({}) };
    let params = json!({ "name": tool, "arguments": arguments, "_meta": { "progressToken": token } });
    message(id, "tools/call", &params)
}

fn cancel(params: &Value) -> String {
    json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": params }).to_string()
}

fn ids(messages: &[Value]) -> Vec<u64> {
    let mut found: Vec<u64> = messages.iter().filter_map(|one| one.get("id").and_then(Value::as_u64)).collect();
    found.sort_unstable();
    found
}

fn told(messages: &[Value]) -> Vec<Value> {
    let progress = messages.iter().filter(|one| at(one, "/method") == PROGRESS);
    progress.map(|one| one.get("params").cloned().unwrap_or_default()).collect()
}

#[test]
fn progress_is_told_with_the_token_while_a_call_is_out_and_nothing_follows_its_answer() -> Tested {
    let door = Door::beating(BEATS)?;
    let messages = door.fed(&[tokened(1, "search", &json!("tok"))], || {})?;
    let wanted: Vec<Value> = (1..=BEATS)
        .map(|beat| json!({ "progressToken": "tok", "progress": beat, "message": "waiting for the engine to start" }))
        .collect();
    assert_eq!(told(&messages), wanted);
    assert_eq!(messages.len(), 4);
    assert_eq!(messages.last().and_then(|last| last.get("id")), Some(&json!(1)));
    assert_eq!(tool_text(&messages, 1)?, (true, "held".to_owned()));
    door.settled();
    Ok(())
}

fn answering_late(hold: &Arc<Hold>) -> io::Result<Acceptor> {
    let hold = Arc::clone(hold);
    Acceptor::start(move |mut stream: TcpStream| {
        let mut received = [0_u8; 4096];
        let length = stream.read(&mut received).unwrap_or_default();
        let marking = received.get(..length).is_some_and(|asked| asked.starts_with(b"GET /v1/mark "));
        let body = if marking { format!("{{\"mark\":\"{MARK}\"}}") } else { "{\"synced\": []}".to_owned() };
        if !marking {
            hold.entered.release();
            assert!(!hold.released.closed_after(MOST_WAIT), "the sync was never released");
        }
        let head = format!("HTTP/1.1 200 OK\r\nServer: sift\r\nContent-Length: {}\r\n\r\n", body.len());
        stream.write_all(format!("{head}{body}").as_bytes()).unwrap_or_default();
    })
}

#[test]
fn a_sync_under_way_says_what_it_waits_for_to_a_number_as_token() -> Tested {
    let door = Door::beating(1)?;
    let server = answering_late(&door.hold)?;
    door.rig.home.put(DOOR, door_text(&server.address, "t").as_bytes())?;
    let messages = door.fed(&[tokened(1, "sync", &json!(7))], || {})?;
    let waiting = "waiting for the sync to index the words";
    assert_eq!(told(&messages), [json!({ "progressToken": 7, "progress": 1, "message": waiting })]);
    assert!(!tool_text(&messages, 1)?.0);
    door.settled();
    Ok(())
}

#[test]
fn a_sync_says_whether_it_waits_for_its_start_or_for_its_pages() -> Tested {
    let said = [("nothing", "waiting for the sync to start"), ("pages", "waiting for the sync to read the pages")];
    for (wait, waiting) in said {
        let door = Door::beating(1)?;
        let server = answering_late(&door.hold)?;
        door.rig.home.put(DOOR, door_text(&server.address, "t").as_bytes())?;
        let params = json!({ "name": "sync", "arguments": { "wait": wait }, "_meta": { "progressToken": 7 } });
        let messages = door.fed(&[message(1, "tools/call", &params)], || {})?;
        assert_eq!(told(&messages), [json!({ "progressToken": 7, "progress": 1, "message": waiting })], "{wait}");
        door.settled();
    }
    Ok(())
}

#[test]
fn a_request_without_a_token_of_text_or_number_is_told_nothing_but_its_answer() -> Tested {
    let door = Door::beating(BEATS)?;
    let odd = [Value::Null, json!(true), json!({ "a": 1 }), json!([1])];
    let mut lines: Vec<String> = odd.iter().zip(2..).map(|(token, id)| tokened(id, "search", token)).collect();
    lines.push(called(1, "collections", &json!({})));
    let messages = door.released(&lines)?;
    assert_eq!(ids(&messages), [1, 2, 3, 4, 5]);
    assert_eq!(messages.len(), 5);
    door.settled();
    Ok(())
}

#[test]
fn a_cancelled_call_gives_up_its_place_and_gets_no_answer() -> Tested {
    let door = Door::beating(BEATS)?;
    let mut lines: Vec<String> = (1..=MOST_FLIGHT).map(|id| called(id, "sync", &json!({}))).collect();
    lines.push(cancel(&json!({ "requestId": 3, "reason": "no longer wanted" })));
    lines.extend([17, 18].map(|id| called(id, "sync", &json!({}))));
    let messages = door.released(&lines)?;
    let answered: Vec<u64> = (1..=18).filter(|id| *id != 3).collect();
    assert_eq!(ids(&messages), answered);
    assert_eq!(tool_text(&messages, 17)?, (true, "held".to_owned()));
    assert_eq!(tool_text(&messages, 18)?, (true, "too many calls at once: wait for an answer first".to_owned()));
    door.settled();
    Ok(())
}

#[test]
fn the_end_of_input_waits_for_no_cancelled_call_and_its_late_answer_is_dropped() -> Tested {
    let door = Door::beating(BEATS)?;
    let named = json!({ "jsonrpc": "2.0", "id": "a", "method": "tools/call", "params": { "name": "collections" } });
    let out = Shared::default();
    let lines = [named.to_string(), cancel(&json!({ "requestId": "a" })), message(2, "ping", &Value::Null)];
    door.written(&lines, || {}, Box::new(out.clone()))?;
    door.settled();
    let written: Vec<Value> = out.text().lines().map(serde_json::from_str).collect::<Result<_, _>>()?;
    assert_eq!(written, [json!({ "jsonrpc": "2.0", "id": 2, "result": {} })]);
    Ok(())
}

#[test]
fn a_cancel_that_names_no_open_call_changes_nothing() -> Tested {
    let door = Door::beating(BEATS)?;
    let mut lines = vec![called(1, "collections", &json!({})), message(9, "ping", &Value::Null)];
    let strangers = [json!(2), json!(9), json!("1"), json!(1.5), Value::Null, json!(true), json!({}), json!([1])];
    lines.extend(strangers.map(|id| cancel(&json!({ "requestId": id }))));
    lines.extend([json!({}), json!([1]), json!(5), Value::Null].map(|params| cancel(&params)));
    lines.push(json!({ "jsonrpc": "2.0", "method": "notifications/cancelled" }).to_string());
    let messages = door.released(&lines)?;
    assert_eq!(ids(&messages), [1, 9]);
    assert_eq!(messages.len(), 2);
    assert_eq!(tool_text(&messages, 1)?, (true, "held".to_owned()));
    door.settled();
    Ok(())
}

#[test]
fn cancelled_calls_that_still_run_are_bounded() -> Tested {
    let door = Door::beating(BEATS)?;
    let mut lines = Vec::new();
    for id in 1..=MOST_RUNNING {
        lines.push(called(id, "collections", &json!({})));
        lines.push(cancel(&json!({ "requestId": id })));
    }
    lines.push(called(99, "collections", &json!({})));
    let messages = door.fed(&lines, || {})?;
    let said = "too many cancelled calls still run: wait a moment, then ask again".to_owned();
    assert_eq!((ids(&messages), tool_text(&messages, 99)?), (vec![99], (true, said)));
    door.settled();
    Ok(())
}

struct Unheard(Arc<Hold>);

impl Write for Unheard {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if String::from_utf8_lossy(buf).contains(PROGRESS) {
            self.0.released.release();
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "the client is gone"));
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn progress_that_cannot_be_written_ends_the_session_with_the_fault() -> Tested {
    let door = Door::beating(BEATS)?;
    let out = Box::new(Unheard(Arc::clone(&door.hold)));
    let ended = door.written(&[tokened(1, "search", &json!("tok"))], || {}, out);
    assert_eq!(ended.map_err(|error| error.to_string()), Err("the client is gone".to_owned()));
    door.settled();
    Ok(())
}

fn hostile_value(random: &mut Seeded) -> Value {
    match random.below(8) {
        0 => Value::Null,
        1 => json!(random.below(2) == 0),
        2 => json!(random.draw()),
        3 => json!(random.words(2)),
        4 => json!([random.word()]),
        5 => json!({ "requestId": random.below(40).saturating_add(MOST_HELD + 1) }),
        6 => json!({ "progressToken": random.word() }),
        _ => json!("\u{0}\u{202e}\u{1f980}\"\\\n"),
    }
}

fn hostile_cancel(random: &mut Seeded) -> String {
    match random.below(4) {
        0 => cancel(&hostile_value(random)),
        1 => cancel(&json!({ "requestId": hostile_value(random), "reason": hostile_value(random) })),
        2 => cancel(&json!({ "requestId": random.below(40).saturating_add(1_000), "_meta": hostile_value(random) })),
        _ => json!({ "jsonrpc": hostile_value(random), "method": "notifications/cancelled", "id": null }).to_string(),
    }
}

#[test]
fn hostile_cancels_and_tokens_cancel_no_call_they_do_not_name() -> Tested {
    let door = Door::beating_once_read(BEATS)?;
    let mut random = Seeded::new(SEED);
    let held: Vec<u64> = (1..=MOST_HELD).collect();
    let mut lines: Vec<String> =
        held.iter().map(|id| tokened(*id, "collections", &hostile_value(&mut random))).collect();
    let mut asked = held.clone();
    for case in 0..HOSTILE_LINES {
        let id = case.saturating_add(100);
        if random.below(3) == 0 {
            let meta = hostile_value(&mut random);
            lines.push(message(id, "ping", &json!({ "_meta": meta })));
            asked.push(id);
        } else {
            lines.push(hostile_cancel(&mut random));
        }
    }
    let messages = door.fed(&lines, || door.hold.read.release())?;
    let answered: Vec<u64> = ids(&messages).into_iter().filter(|id| asked.contains(id)).collect();
    assert_eq!(answered, asked);
    let stray: Vec<&Value> = messages.iter().filter(|one| at(one, "/jsonrpc") != "2.0").collect();
    assert_eq!(stray, Vec::<&Value>::new());
    for id in held {
        assert_eq!(tool_text(&messages, id)?, (true, "held".to_owned()), "{id}");
    }
    door.settled();
    Ok(())
}
