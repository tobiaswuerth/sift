use std::io::{self, Cursor, Read, Write};
use std::sync::Arc;
use std::time::Duration;

use sift_infer::serve::serve;
use sift_proto::message::{Message, Ticket};
use sift_proto::stream::receive;
use sift_testkit::latch::Latch;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::rig::model;
use crate::serve::{TOKEN, call, described, encoded, hello};

const GATED: Duration = Duration::from_secs(8);

#[derive(Default)]
struct Held {
    stuck: Latch,
    left: Latch,
}

struct Halves {
    first: Cursor<Vec<u8>>,
    rest: Cursor<Vec<u8>>,
    held: Arc<Held>,
}

impl Read for Halves {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.first.read(buf)?;
        if read > 0 {
            return Ok(read);
        }
        if self.held.stuck.closed_after(GATED) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.rest.read(buf)
    }
}

impl Drop for Halves {
    fn drop(&mut self) {
        self.held.left.release();
    }
}

struct Holding {
    written: Vec<u8>,
    flushes: usize,
    held: Arc<Held>,
}

impl Write for Holding {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flushes = self.flushes.saturating_add(1);
        if self.flushes == 2 {
            self.held.stuck.release();
            if self.held.left.closed_after(GATED) {
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
        Ok(())
    }
}

struct Session {
    ended: io::Result<()>,
    answered: Vec<u64>,
}

fn stuck_at_the_first(calls: &[Message], lost: usize) -> Result<Session, Box<dyn std::error::Error>> {
    let (_folder, package, loaded) = model(TinyModel::Qwen3)?;
    let (one, others) = calls.split_first().ok_or("a call")?;
    let (first, mut rest) = (encoded(&[hello(), one.clone()])?, encoded(others)?);
    rest.truncate(rest.len().saturating_sub(lost));
    let held = Arc::new(Held::default());
    let from = Halves { first: Cursor::new(first), rest: Cursor::new(rest), held: Arc::clone(&held) };
    let mut to = Holding { written: Vec::new(), flushes: 0, held };
    let ended = serve(&loaded, &described(&package), TOKEN, from, &mut to);
    let mut heard = to.written.as_slice();
    let mut answered = Vec::new();
    while let Some(message) = receive(&mut heard)? {
        if let Message::Vectors { id, .. } | Message::Refused { id, .. } | Message::Failed { id, .. } = message {
            answered.push(id);
        }
    }
    Ok(Session { ended, answered })
}

fn encodes(ids: std::ops::RangeInclusive<u64>) -> Vec<Message> {
    ids.map(|id| Message::Encode { call: call(id), rows: vec![vec![1, 5, 2]] }).collect()
}

#[test]
fn the_end_of_the_caller_is_heard_while_a_call_is_stuck_and_the_queue_is_full() -> Tested {
    let Session { ended, answered } = stuck_at_the_first(&encodes(1..=9), 0)?;
    ended?;
    assert_eq!(answered, (1..=9).collect::<Vec<_>>());
    Ok(())
}

#[test]
fn a_caller_that_sends_more_than_the_queue_holds_is_answered_what_it_holds_and_read_no_further() -> Tested {
    let Session { ended, answered } = stuck_at_the_first(&encodes(1..=11), 1)?;
    let told = ended.err().map(|error| (error.kind(), error.to_string()));
    let said = "the caller sent more than 8 calls ahead of their answers: use the same sift on both ends";
    assert_eq!(told, Some((io::ErrorKind::InvalidData, said.to_owned())));
    assert_eq!(answered, (1..=9).collect::<Vec<_>>());
    Ok(())
}

#[test]
fn an_urgent_call_of_either_kind_is_answered_before_the_bulk_calls_queued_ahead_of_it() -> Tested {
    let urgent = Ticket { id: 5, urgent: true, budget_ms: 0 };
    let rows = vec![vec![1, 5, 2]];
    for asked in [Message::Encode { call: urgent, rows: rows.clone() }, Message::Rank { call: urgent, pairs: rows }] {
        let mut calls = encodes(1..=4);
        calls.push(asked);
        let Session { ended, answered } = stuck_at_the_first(&calls, 0)?;
        ended?;
        assert_eq!(answered, [1, 5, 2, 3, 4]);
    }
    Ok(())
}
