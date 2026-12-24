use std::io::{self, BufRead, Cursor, Read, Write};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use sift_engine::door::DOOR;
use sift_serve::mcp::{MCP_DRAIN, serve};
use sift_testkit::wire::{Canned, Shared};

use crate::mcp::{called, held, message, reply, session};
use crate::rig::{Engines, MARK, Rig, Tested, at, caller, door_text};

const MOST_LINE: usize = 8 << 20;
const HELD_OPEN: Duration = Duration::from_secs(30);

fn ping_padded_to(length: usize) -> String {
    let bare = "{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"ping\",\"pad\":\"\"}".len();
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"ping\",\"pad\":\"{}\"}}",
        "x".repeat(length.saturating_sub(bare))
    )
}

fn parse_errors(messages: &[Value]) -> usize {
    messages.iter().filter(|one| one.pointer("/error/code") == Some(&json!(-32_700))).count()
}

#[test]
fn a_line_over_eight_mib_is_answered_once_with_a_parse_error_and_skipped_to_its_end() -> Tested {
    let lines = [
        message(1, "ping", &Value::Null),
        ping_padded_to(2 * MOST_LINE + MOST_LINE / 2),
        message(2, "ping", &Value::Null),
    ];
    let messages = session(&lines)?;
    assert_eq!(messages.len(), 3, "{messages:?}");
    assert_eq!(parse_errors(&messages), 1);
    assert!(
        reply(&messages, 1)?.get("result") == Some(&json!({}))
            && reply(&messages, 2)?.get("result") == Some(&json!({}))
    );
    let garbled = messages.iter().find(|one| one.get("id") == Some(&Value::Null)).ok_or("a parse error")?;
    assert_eq!(at(garbled, "/error/message"), "Parse error: the line is longer than 8 MiB");
    Ok(())
}

#[test]
fn a_line_of_exactly_eight_mib_with_its_newline_is_read_and_one_byte_more_is_not() -> Tested {
    let fits = session(&[ping_padded_to(MOST_LINE - 1), message(2, "ping", &Value::Null)])?;
    assert_eq!((parse_errors(&fits), fits.len()), (0, 2), "{} messages", fits.len());
    let over = session(&[ping_padded_to(MOST_LINE), message(2, "ping", &Value::Null)])?;
    assert_eq!((parse_errors(&over), over.len()), (1, 2));
    assert_eq!(reply(&over, 2)?.get("result"), Some(&json!({})));
    Ok(())
}

#[test]
fn a_last_line_over_eight_mib_that_never_ends_is_answered_once() -> Tested {
    let messages = session(&[message(1, "ping", &Value::Null), ping_padded_to(MOST_LINE + MOST_LINE / 8)])?;
    assert_eq!((parse_errors(&messages), messages.len()), (1, 2));
    Ok(())
}

#[test]
fn a_line_that_is_not_utf8_is_answered_with_a_parse_error_and_not_run() -> Tested {
    let (held, out) = (held()?, Shared::default());
    let mut line = called(1, "search", &json!({ "query": "wireguard" })).into_bytes();
    let place = line.windows(4).position(|window| window == b"wire").ok_or("the word")?;
    *line.get_mut(place).ok_or("a byte")? = 0xFC;
    serve(&held.caller, &mut Cursor::new(line), Box::new(out.clone()), MCP_DRAIN)?;
    let answered: Value = serde_json::from_str(&out.text())?;
    let said = format!("Parse error: the line is not UTF-8: invalid utf-8 sequence of 1 bytes from index {place}");
    assert_eq!(at(&answered, "/error/message"), said);
    assert_eq!((parse_errors(std::slice::from_ref(&answered)), answered.get("id")), (1, Some(&Value::Null)));
    Ok(())
}

#[test]
fn params_that_are_a_list_are_an_invalid_request_and_run_nothing() -> Tested {
    let search = json!([null, "search", { "query": "wireguard" }]);
    let listed = json!({ "name": "collections", "_meta": ["2025-06-18"] });
    let lines = [search, json!([]), listed].map(|params| message(1, "tools/call", &params));
    let messages = session(&lines)?;
    let codes: Vec<_> = messages.iter().map(|one| one.pointer("/error/code").cloned()).collect();
    assert_eq!(codes, vec![Some(json!(-32_600)); 3], "{messages:?}");
    Ok(())
}

#[test]
fn params_with_an_empty_meta_are_taken_and_one_of_the_wrong_kind_is_named() -> Tested {
    let named = |given: Value| message(1, "tools/call", &given);
    let version = "io.modelcontextprotocol/protocolVersion";
    let lines = [
        message(1, "ping", &json!({ "_meta": null, "name": null })),
        named(json!({ "name": 5 })),
        named(json!({ "name": "search", "_meta": { version: ["2025-06-18"] } })),
        named(json!({ "name": "search", "_meta": 5 })),
        message(1, "initialize", &json!({ "protocolVersion": 5 })),
        message(1, "ping", &json!(5)),
    ];
    let messages = session(&lines)?;
    assert_eq!(messages.first().and_then(|one| one.get("result")), Some(&json!({})));
    let said: Vec<String> = messages.iter().skip(1).map(|one| at(one, "/error/message")).collect();
    let places = ["`name` must be a text", &format!("`{version}` must be a text"), "`_meta` must be an object"];
    let expected = [places.as_slice(), &["`protocolVersion` must be a text", "`params` must be an object"]].concat();
    assert_eq!(said, expected.iter().map(|place| format!("Invalid Request: {place}")).collect::<Vec<_>>());
    Ok(())
}

#[test]
fn a_session_whose_calls_get_no_answer_after_its_input_ended_says_how_many() -> Tested {
    let silent = Canned::marked(MARK, Vec::new(), HELD_OPEN)?;
    let rig = Rig::seeded()?;
    rig.home.put(DOOR, door_text(&silent.address, "t").as_bytes())?;
    let calling = Arc::new(caller(&rig.home, &Engines::new()));
    let out = Shared::default();
    let lines = [called(1, "collections", &json!({})), called(2, "collections", &json!({}))].join("\n");
    let short = Duration::from_millis(50);
    let ended = serve(&calling, &mut Cursor::new(lines), Box::new(out.clone()), short);
    let said = "the input ended, and 50 ms later 2 of its calls had no answer".to_owned();
    assert_eq!(ended.map_err(|error| (error.kind(), error.to_string())), Err((io::ErrorKind::TimedOut, said)));
    assert_eq!(out.text(), "");
    Ok(())
}

struct Refusing;

impl Write for Refusing {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "the client is gone"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn an_answer_that_cannot_be_written_ends_the_session_with_that_error() -> Tested {
    let held = held()?;
    for lines in [vec![message(1, "ping", &Value::Null)], vec![called(1, "collections", &json!({}))]] {
        let mut input = Cursor::new(lines.join("\n").into_bytes());
        let ended = serve(&held.caller, &mut input, Box::new(Refusing), MCP_DRAIN);
        assert_eq!(
            ended.map_err(|error| (error.kind(), error.to_string())),
            Err((io::ErrorKind::BrokenPipe, "the client is gone".to_owned()))
        );
    }
    Ok(())
}

struct Lasting {
    asked: Cursor<Vec<u8>>,
}

impl Read for Lasting {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.fill_buf()?.read(buf)
    }
}

impl BufRead for Lasting {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.asked.fill_buf()?.is_empty() {
            self.asked = Cursor::new(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n".to_vec());
        }
        self.asked.fill_buf()
    }

    fn consume(&mut self, amount: usize) {
        self.asked.consume(amount);
    }
}

#[test]
fn a_client_that_takes_no_answers_ends_the_session_while_its_input_goes_on() -> Tested {
    let held = held()?;
    let mut input = Lasting { asked: Cursor::new(format!("{}\n", called(1, "collections", &json!({}))).into_bytes()) };
    let ended = serve(&held.caller, &mut input, Box::new(Refusing), MCP_DRAIN);
    assert_eq!(ended.map_err(|error| error.kind()), Err(io::ErrorKind::BrokenPipe));
    Ok(())
}
