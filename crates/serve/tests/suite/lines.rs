use std::io::{self, Cursor, Write};

use serde_json::{Value, json};
use sift_serve::mcp::serve;

use crate::mcp::{called, held, message, reply, session};
use crate::rig::{Tested, at};

const MOST_LINE: usize = 8 << 20;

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
        let ended = serve(&held.caller, &mut input, Box::new(Refusing));
        assert_eq!(
            ended.map_err(|error| (error.kind(), error.to_string())),
            Err((io::ErrorKind::BrokenPipe, "the client is gone".to_owned()))
        );
    }
    Ok(())
}
