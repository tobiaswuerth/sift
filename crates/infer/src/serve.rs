use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::num::at;
use sift_core::secret::same;
use sift_proto::message::{Message, Model, VERSION};
use sift_proto::stream::{receive, receive_within, send};
use sift_sched::pool::{alongside, spawned};

use crate::loaded::Loaded;
use crate::session::Breakdown;

const MOST_GREETING: u64 = 4 << 10;
pub const QUEUED: usize = 8;
const CALLER_IDLE: Duration = Duration::from_mins(15);
const GREETING_WAIT: Duration = Duration::from_secs(5);
const REPORT_WAIT: Duration = Duration::from_secs(5);
pub const REPORT_QUEUE: usize = 16;
const REFUSED: &str = "the greeting names another protocol version or a wrong token: use the same sift on both ends";
const OVERRUN: &str = "ahead of their answers: use the same sift on both ends";

#[derive(Default)]
struct Calls {
    held: Mutex<Inbox>,
    changed: Condvar,
}

#[derive(Default)]
struct Inbox {
    urgent: VecDeque<Message>,
    bulk: VecDeque<Message>,
    read: bool,
    gone: bool,
    error: Option<io::Error>,
}

impl Inbox {
    fn idle(&self) -> bool {
        self.urgent.is_empty() && self.bulk.is_empty() && !self.read
    }

    fn full(&self) -> bool {
        self.urgent.len().saturating_add(self.bulk.len()) >= QUEUED
    }

    fn break_off(&mut self, error: io::Error) {
        (self.read, self.error) = (true, Some(error));
    }

    fn enqueue(&mut self, message: Message) {
        let urgent = matches!(&message, Message::Encode { call, .. } | Message::Rank { call, .. } if call.urgent);
        if urgent {
            self.urgent.push_back(message);
        } else {
            self.bulk.push_back(message);
        }
    }
}

fn overrun() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("the caller sent more than {QUEUED} calls {OVERRUN}"))
}

impl Calls {
    fn hear(&self, mut from: impl Read) {
        loop {
            let heard = receive(&mut from);
            let mut held = locked(&self.held);
            match heard {
                Ok(Some(Message::Bye) | None) => held.read = true,
                Ok(Some(message)) if !held.full() => held.enqueue(message),
                Ok(Some(_)) => held.break_off(overrun()),
                Err(error) => held.break_off(error),
            }
            let stop = held.read || held.gone;
            drop(held);
            self.changed.notify_all();
            if stop {
                return;
            }
        }
    }

    fn next(&self) -> io::Result<Option<Message>> {
        let mut held = locked(&self.held);
        while held.idle() {
            held = awaited(&self.changed, held, CALLER_IDLE, |held| held.idle());
        }
        let next = held.urgent.pop_front().or_else(|| held.bulk.pop_front());
        let error = if next.is_none() { held.error.take() } else { None };
        drop(held);
        self.changed.notify_all();
        error.map_or(Ok(next), Err)
    }

    fn leave(&self) {
        locked(&self.held).gone = true;
        self.changed.notify_all();
    }
}

pub fn serve(
    model: &Loaded,
    described: &Model,
    token: &str,
    mut from: impl Read + Send,
    to: &mut dyn Write,
) -> io::Result<()> {
    if !welcome(described, token, &mut from, to)? {
        return Ok(());
    }
    answer_all(model, described, from, to)
}

fn welcome(described: &Model, token: &str, from: &mut impl Read, to: &mut dyn Write) -> io::Result<bool> {
    let greeted = receive_within(from, MOST_GREETING)?;
    let welcome = greeted.is_some_and(|hello| {
        matches!(hello, Message::Hello { version, token: given, .. } if version == VERSION && same(&given, token))
    });
    if welcome {
        send(to, &Message::Ready(described.clone()))?;
        return Ok(true);
    }
    send(to, &Message::Failed { id: 0, reason: REFUSED.to_owned() })?;
    Ok(false)
}

fn answer_all(model: &Loaded, described: &Model, from: impl Read + Send, to: &mut dyn Write) -> io::Result<()> {
    let calls = Calls::default();
    let answered = alongside(vec![|| calls.hear(from)], || {
        let done = answer(model, described, &calls, to);
        calls.leave();
        done
    });
    answered.main
}

fn attend(model: &Loaded, described: &Model, token: &str, from: &mut TcpStream, to: &mut TcpStream) -> io::Result<()> {
    if !welcome(described, token, from, to)? {
        return Ok(());
    }
    from.set_read_timeout(Some(CALLER_IDLE))?;
    answer_all(model, described, from, to)
}

fn answer(model: &Loaded, described: &Model, calls: &Calls, to: &mut dyn Write) -> io::Result<()> {
    while let Some(message) = calls.next()? {
        let answer = if let Message::Encode { call, rows } = &message {
            let width = described.width;
            fitting(described, call.id, rows, || {
                failed(call.id, model.embed(rows).map(|values| Message::Vectors { id: call.id, width, values }))
            })
        } else if let Message::Rank { call, pairs } = &message {
            fitting(described, call.id, pairs, || {
                failed(call.id, model.score(pairs).map(|values| Message::Scores { id: call.id, values }))
            })
        } else {
            Message::Failed { id: 0, reason: "only encode and rank are answered".to_owned() }
        };
        send(to, &answer)?;
    }
    Ok(())
}

fn fitting(described: &Model, id: u64, rows: &[Vec<u32>], run: impl FnOnce() -> Message) -> Message {
    let most = at(described.most_rows);
    if rows.len() <= most {
        return run();
    }
    let reason = format!(
        "a call of {} rows is more than the {most} this worker takes at once: split it into smaller calls",
        rows.len()
    );
    Message::Refused { id, reason }
}

fn failed(id: u64, result: Result<Message, Breakdown>) -> Message {
    result.unwrap_or_else(|error| {
        let reason = error.to_string();
        if error.harmless() { Message::Refused { id, reason } } else { Message::Failed { id, reason } }
    })
}

fn drain(log: &mut dyn Write, heard: &mpsc::Receiver<String>) -> io::Result<()> {
    while let Ok(line) = heard.try_recv() {
        writeln!(log, "{line}")?;
    }
    Ok(())
}

pub fn answering(
    model: &Loaded,
    described: &Model,
    token: &str,
    callers: &mut dyn Iterator<Item = io::Result<TcpStream>>,
    log: &mut dyn Write,
) -> io::Result<()> {
    let (announced, heard) = mpsc::sync_channel::<String>(REPORT_QUEUE);
    for caller in callers {
        drain(log, &heard)?;
        let mut writing = match caller {
            Ok(writing) => writing,
            Err(error) => {
                writeln!(log, "sift-model: a caller could not be taken: {error}")?;
                continue;
            }
        };
        writing.set_read_timeout(Some(GREETING_WAIT))?;
        writing.set_nodelay(true)?;
        let mut reading = writing.try_clone()?;
        let serving = model.clone();
        let described = described.clone();
        let token = token.to_owned();
        let report = announced.clone();
        let running = spawned("sift-model-caller", move || {
            let line = attend(&serving, &described, &token, &mut reading, &mut writing)
                .err()
                .map(|error| format!("sift-model: a caller was dropped: {error}"));
            if let Some(line) = line {
                let sent = report.send(line);
                drop(sent);
            }
        })?;
        drop(running);
    }
    drop(announced);
    while let Ok(line) = heard.recv_timeout(REPORT_WAIT) {
        writeln!(log, "{line}")?;
    }
    Ok(())
}

pub fn listen(model: &Loaded, described: &Model, token: &str, address: &str, log: &mut dyn Write) -> io::Result<()> {
    if token.is_empty() {
        let reason = "other machines are answered only with a token: give --token";
        return Err(io::Error::new(io::ErrorKind::InvalidInput, reason));
    }
    let listener = TcpListener::bind(address)?;
    writeln!(log, "sift-model: answering on {} with {}", listener.local_addr()?, described.device)?;
    answering(model, described, token, &mut listener.incoming(), log)
}
