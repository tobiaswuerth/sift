use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Write};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::text::told;
use sift_proto::message::Message;
use sift_proto::stream::{receive, send};

pub(crate) const SILENT: &str = "the model worker ended without an answer: run it by hand to see why";
const UNASKED: &str = "the model worker answered a call it was not asked: use the same sift on both ends";
/// How long the writer rests at a time while nothing is to be sent; it ends with the link.
const IDLE: Duration = Duration::from_secs(60);

/// A link to a model worker, shared by its callers and two threads: the writer sends what callers put out, one message
/// at a time, and the reader matches answers to calls by id. No caller writes, so none waits longer than its patience,
/// even on a worker that stops reading. Every message put out belongs to a caller waiting for its answer, or is the
/// closing `Bye`, so the queue holds at most one message for each calling thread. The greeting is call 0.
#[derive(Default)]
pub(crate) struct Link {
    held: Mutex<Waiting>,
    changed: Condvar,
}

#[derive(Default)]
struct Waiting {
    outgoing: VecDeque<Message>,
    asked: HashSet<u64>,
    /// Calls given up before their answer came: it is let go when it comes.
    abandoned: HashSet<u64>,
    answered: HashMap<u64, Message>,
    broken: Option<String>,
}

impl Link {
    /// Sends `message` as call `id` and waits at most `most` for its answer. Past it, the call is given up where
    /// `giving_up`, else the link counts as broken.
    pub(crate) fn call(
        &self,
        id: u64,
        message: Message,
        (most, giving_up): (Duration, bool),
    ) -> Result<Message, String> {
        let mut waiting = locked(&self.held);
        if let Some(reason) = &waiting.broken {
            return Err(reason.clone());
        }
        waiting.asked.insert(id);
        waiting.outgoing.push_back(message);
        self.changed.notify_all();
        let pending = |waiting: &mut Waiting| !waiting.answered.contains_key(&id) && waiting.broken.is_none();
        let mut waiting = awaited(&self.changed, waiting, most, pending);
        waiting.asked.remove(&id);
        if let Some(answer) = waiting.answered.remove(&id) {
            return Ok(answer);
        }
        if giving_up && waiting.broken.is_none() {
            waiting.abandoned.insert(id);
            return Err(format!("the model worker did not answer within {} ms", most.as_millis()));
        }
        let late = || format!("the model worker did not answer within {} ms: it is ended", most.as_millis());
        let reason = waiting.broken.get_or_insert_with(late).clone();
        drop(waiting);
        self.changed.notify_all();
        Err(reason)
    }

    /// Puts out the closing `Bye`, unless the link is broken.
    pub(crate) fn close(&self) {
        let mut waiting = locked(&self.held);
        if waiting.broken.is_none() {
            waiting.outgoing.push_back(Message::Bye);
        }
        drop(waiting);
        self.changed.notify_all();
    }

    /// Waits at most `most` for the link to end, as a worker told to end ends it.
    pub(crate) fn ended(&self, most: Duration) {
        drop(awaited(&self.changed, locked(&self.held), most, |waiting| waiting.broken.is_none()));
    }

    pub(crate) fn broken(&self) -> Option<String> {
        locked(&self.held).broken.clone()
    }

    /// Sends what callers put out until the link breaks; after `Bye` the worker ends it.
    pub(crate) fn write(&self, to: &mut dyn Write) {
        loop {
            let pending = |waiting: &mut Waiting| waiting.outgoing.is_empty() && waiting.broken.is_none();
            let mut waiting = awaited(&self.changed, locked(&self.held), IDLE, pending);
            if waiting.broken.is_some() {
                return;
            }
            let Some(next) = waiting.outgoing.pop_front() else { continue };
            drop(waiting);
            // A send that fails needs no record here: the reader sees the link end, or the call's patience runs out.
            if send(to, &next).is_err() {
                return;
            }
        }
    }

    /// Reads answers until the link ends or breaks; an answer to no call in flight breaks it.
    pub(crate) fn read(&self, from: &mut dyn Read) {
        loop {
            let heard = receive(from);
            let mut waiting = locked(&self.held);
            let fault = match heard {
                Ok(None | Some(Message::Bye)) => Some(SILENT.to_owned()),
                Ok(Some(answer)) => match called(&answer) {
                    Some(id) if waiting.asked.contains(&id) => {
                        waiting.answered.insert(id, answer);
                        None
                    }
                    Some(id) if waiting.abandoned.remove(&id) => None,
                    _ => Some(if let Message::Failed { id: 0, reason } = answer { reason } else { UNASKED.to_owned() }),
                },
                Err(error) => Some(told(error)),
            };
            let ended = fault.is_some();
            if let Some(reason) = fault {
                waiting.broken.get_or_insert(reason);
            }
            drop(waiting);
            self.changed.notify_all();
            if ended {
                return;
            }
        }
    }
}

/// The call a message answers: `Ready` the greeting, call 0.
const fn called(answer: &Message) -> Option<u64> {
    match answer {
        Message::Ready(_) => Some(0),
        Message::Vectors { id, .. } | Message::Scores { id, .. } | Message::Failed { id, .. } => Some(*id),
        _ => None,
    }
}
