use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Write};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::text::told;
use sift_proto::message::Message;
use sift_proto::stream::{receive, send};

use crate::WorkerFault;

pub(crate) const SILENT: &str = "the model worker ended without an answer: run it by hand to see why";
const UNASKED: &str = "the model worker answered a call it was not asked: use the same sift on both ends";
const LINK_IDLE: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(crate) struct Link {
    held: Mutex<Waiting>,
    changed: Condvar,
}

#[derive(Default)]
struct Waiting {
    outgoing: VecDeque<Message>,
    asked: HashSet<u64>,
    abandoned: HashSet<u64>,
    answered: HashMap<u64, Message>,
    broken: Option<String>,
}

#[derive(Clone, Copy)]
pub(crate) struct Limit {
    pub(crate) most: Duration,
    pub(crate) giving_up: bool,
}

impl Link {
    pub(crate) fn call(&self, id: u64, message: Message, wait: Limit) -> Result<Message, WorkerFault> {
        let Limit { most, giving_up } = wait;
        let mut waiting = locked(&self.held);
        if let Some(reason) = &waiting.broken {
            return Err(WorkerFault::Ended(reason.clone()));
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
            return Err(WorkerFault::Late(most));
        }
        let late = || format!("{}: it is ended", WorkerFault::Late(most));
        let reason = waiting.broken.get_or_insert_with(late).clone();
        drop(waiting);
        self.changed.notify_all();
        Err(WorkerFault::Ended(reason))
    }

    pub(crate) fn close(&self) {
        let mut waiting = locked(&self.held);
        if waiting.broken.is_none() {
            waiting.outgoing.push_back(Message::Bye);
        }
        drop(waiting);
        self.changed.notify_all();
    }

    pub(crate) fn await_end(&self, most: Duration) {
        drop(awaited(&self.changed, locked(&self.held), most, |waiting| waiting.broken.is_none()));
    }

    pub(crate) fn broken(&self) -> Option<WorkerFault> {
        locked(&self.held).broken.clone().map(WorkerFault::Ended)
    }

    pub(crate) fn write(&self, to: &mut dyn Write) {
        loop {
            let pending = |waiting: &mut Waiting| waiting.outgoing.is_empty() && waiting.broken.is_none();
            let mut waiting = awaited(&self.changed, locked(&self.held), LINK_IDLE, pending);
            if waiting.broken.is_some() {
                return;
            }
            let Some(next) = waiting.outgoing.pop_front() else { continue };
            drop(waiting);
            if send(to, &next).is_err() {
                return;
            }
        }
    }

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

const fn called(answer: &Message) -> Option<u64> {
    match answer {
        Message::Ready(_) => Some(0),
        Message::Vectors { id, .. } | Message::Scores { id, .. } | Message::Failed { id, .. } => Some(*id),
        _ => None,
    }
}
