use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_proto::message::{Message, Model, VERSION};
use sift_proto::stream::{receive, send};
use sift_sched::pool::alongside;

use crate::loaded::Loaded;

const IDLE: Duration = Duration::from_mins(15);
const REFUSED: &str = "the greeting names another protocol version or a wrong token: use the same sift on both ends";
/// Calls read ahead of the one being answered: enough that the model never waits for the next batch to arrive.
const QUEUED: usize = 8;

/// Calls read and not yet answered. An urgent call is answered before every bulk call, so a search waits for at most
/// the batch the model is running.
#[derive(Default)]
struct Calls {
    held: Mutex<Held>,
    changed: Condvar,
}

#[derive(Default)]
struct Held {
    urgent: VecDeque<Message>,
    bulk: VecDeque<Message>,
    read: bool,
    gone: bool,
    error: Option<io::Error>,
}

impl Held {
    fn full(&self) -> bool {
        self.urgent.len() + self.bulk.len() >= QUEUED
    }
}

impl Calls {
    fn until<'a>(&'a self, mut held: MutexGuard<'a, Held>, pending: fn(&Held) -> bool) -> MutexGuard<'a, Held> {
        while pending(&held) {
            held = awaited(&self.changed, held, IDLE, |held| pending(held));
        }
        held
    }

    fn heard(&self, from: &mut (dyn Read + Send)) {
        loop {
            let heard = receive(from);
            let mut held = self.until(locked(&self.held), |held| held.full() && !held.gone);
            match heard {
                Ok(Some(Message::Bye) | None) => held.read = true,
                Ok(Some(message)) => {
                    let urgent =
                        matches!(&message, Message::Encode { call, .. } | Message::Rank { call, .. } if call.urgent);
                    if urgent { held.urgent.push_back(message) } else { held.bulk.push_back(message) }
                }
                Err(error) => (held.read, held.error) = (true, Some(error)),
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
        let mut held =
            self.until(locked(&self.held), |held| held.urgent.is_empty() && held.bulk.is_empty() && !held.read);
        let next = held.urgent.pop_front().or_else(|| held.bulk.pop_front());
        let error = if next.is_none() { held.error.take() } else { None };
        drop(held);
        self.changed.notify_all();
        error.map_or(Ok(next), Err)
    }

    fn gone(&self) {
        locked(&self.held).gone = true;
        self.changed.notify_all();
    }
}

pub fn served(
    model: &Loaded,
    described: &Model,
    token: &str,
    from: &mut (dyn Read + Send),
    to: &mut dyn Write,
) -> io::Result<()> {
    let greeted = receive(from)?;
    let welcome =
        matches!(&greeted, Some(Message::Hello { version, token: given }) if *version == VERSION && given == token);
    if !welcome {
        return send(to, &Message::Failed { id: 0, reason: REFUSED.to_owned() });
    }
    send(to, &Message::Ready(described.clone()))?;
    let calls = Calls::default();
    let (_, done) = alongside(vec![|| calls.heard(from)], || {
        let done = answered(model, described, &calls, to);
        calls.gone();
        done
    });
    done
}

fn answered(model: &Loaded, described: &Model, calls: &Calls, to: &mut dyn Write) -> io::Result<()> {
    while let Some(message) = calls.next()? {
        let answer = match message {
            Message::Encode { call, rows } => {
                let width = described.width;
                failed(call.id, model.embed(&rows).map(|values| Message::Vectors { id: call.id, width, values }))
            }
            Message::Rank { call, pairs } => {
                failed(call.id, model.score(&pairs).map(|values| Message::Scores { id: call.id, values }))
            }
            _ => Message::Failed { id: 0, reason: "only encode and rank are answered".to_owned() },
        };
        send(to, &answer)?;
    }
    Ok(())
}

fn failed(id: u64, result: candle_core::Result<Message>) -> Message {
    result.unwrap_or_else(|error| Message::Failed { id, reason: error.to_string() })
}

pub fn answering(
    model: &Loaded,
    described: &Model,
    token: &str,
    callers: &mut dyn Iterator<Item = io::Result<TcpStream>>,
    log: &mut dyn Write,
) -> io::Result<()> {
    for caller in callers {
        // A caller that could not be taken, as one that hung up first, costs no other its turn.
        let mut writing = match caller {
            Ok(writing) => writing,
            Err(error) => {
                writeln!(log, "sift-model: a caller could not be taken: {error}").ok();
                continue;
            }
        };
        writing.set_read_timeout(Some(IDLE))?;
        writing.set_nodelay(true)?;
        let mut reading = writing.try_clone()?;
        if let Err(error) = served(model, described, token, &mut reading, &mut writing) {
            writeln!(log, "sift-model: a caller was dropped: {error}").ok();
        }
    }
    Ok(())
}

pub fn listened(model: &Loaded, described: &Model, token: &str, address: &str, log: &mut dyn Write) -> io::Result<()> {
    if token.is_empty() {
        let reason = "other machines are answered only with a token: give --token";
        return Err(io::Error::new(io::ErrorKind::InvalidInput, reason));
    }
    let listener = TcpListener::bind(address)?;
    writeln!(log, "sift-model: answering on {} with {}", listener.local_addr()?, described.device).ok();
    answering(model, described, token, &mut listener.incoming(), log)
}
