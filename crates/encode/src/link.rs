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
pub const MOST_BATCHES: usize = 2;
pub const MOST_PENDING: usize = 64;
pub const CROWDED: &str = "the model worker has too many calls waiting: try again when it has answered some";

#[derive(Default)]
pub(crate) struct Link {
    held: Mutex<Waiting>,
    changed: Condvar,
}

struct Queued {
    message: Message,
    id: u64,
}

#[derive(Default)]
struct Waiting {
    urgent: VecDeque<Message>,
    bulk: VecDeque<Queued>,
    asked: HashSet<u64>,
    in_flight: HashSet<u64>,
    abandoned: HashSet<u64>,
    answered: HashMap<u64, Message>,
    broken: Option<String>,
}

impl Waiting {
    fn enqueue(&mut self, message: Message) {
        let call = match &message {
            Message::Encode { call, .. } | Message::Rank { call, .. } | Message::Convert { call, .. } => {
                Some((call.id, call.urgent))
            }
            Message::Hello { .. }
            | Message::Ready(_)
            | Message::Vectors { .. }
            | Message::Scores { .. }
            | Message::Failed { .. }
            | Message::Blocks { .. }
            | Message::Bye => None,
        };
        let Some((id, urgent)) = call else {
            self.urgent.push_back(message);
            return;
        };
        if urgent {
            self.urgent.push_back(message);
            return;
        }
        self.bulk.push_back(Queued { message, id });
    }

    fn due(&self) -> bool {
        !self.urgent.is_empty() || (!self.bulk.is_empty() && self.in_flight.len() < MOST_BATCHES)
    }

    fn pop(&mut self) -> Option<Message> {
        if let Some(message) = self.urgent.pop_front() {
            return Some(message);
        }
        let queued = self.bulk.pop_front()?;
        self.in_flight.insert(queued.id);
        Some(queued.message)
    }

    fn full(&self) -> bool {
        let queued = self.urgent.len().saturating_add(self.bulk.len());
        let held = [queued, self.asked.len(), self.abandoned.len(), self.answered.len()];
        held.into_iter().max().unwrap_or(0) >= MOST_PENDING
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Limit {
    pub(crate) most: Duration,
    pub(crate) giving_up: bool,
}

impl Link {
    pub(crate) fn send(&self, id: u64, message: Message) -> Result<(), WorkerFault> {
        let mut waiting = locked(&self.held);
        if let Some(reason) = &waiting.broken {
            return Err(WorkerFault::Ended(reason.clone()));
        }
        if waiting.full() {
            return Err(WorkerFault::Refused(CROWDED.to_owned()));
        }
        waiting.asked.insert(id);
        waiting.enqueue(message);
        drop(waiting);
        self.changed.notify_all();
        Ok(())
    }

    pub(crate) fn await_answer(&self, id: u64, wait: Limit) -> Result<Message, WorkerFault> {
        let Limit { most, giving_up } = wait;
        let waiting = locked(&self.held);
        let pending = |held: &mut Waiting| !held.answered.contains_key(&id) && held.broken.is_none();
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

    pub(crate) fn call(&self, id: u64, message: Message, wait: Limit) -> Result<Message, WorkerFault> {
        self.send(id, message)?;
        self.await_answer(id, wait)
    }

    pub(crate) fn close(&self) {
        let mut waiting = locked(&self.held);
        if waiting.broken.is_none() {
            waiting.enqueue(Message::Bye);
        }
        drop(waiting);
        self.changed.notify_all();
    }

    pub(crate) fn end(&self, reason: String) {
        let mut waiting = locked(&self.held);
        if waiting.broken.is_none() {
            waiting.broken = Some(reason);
        }
        drop(waiting);
        self.changed.notify_all();
    }

    pub(crate) fn await_end(&self, most: Duration) {
        let waiting = awaited(&self.changed, locked(&self.held), most, |waiting| waiting.broken.is_none());
        drop(waiting);
    }

    pub(crate) fn broken(&self) -> Option<WorkerFault> {
        locked(&self.held).broken.clone().map(WorkerFault::Ended)
    }

    pub(crate) fn write(&self, to: &mut dyn Write) {
        loop {
            let pending = |held: &mut Waiting| !held.due() && held.broken.is_none();
            let mut waiting = awaited(&self.changed, locked(&self.held), LINK_IDLE, pending);
            if waiting.broken.is_some() {
                return;
            }
            let Some(next) = waiting.pop() else { continue };
            drop(waiting);
            if let Err(error) = send(to, &next) {
                self.end(format!("the model worker could not be told: {}", told(error)));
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
                        waiting.in_flight.remove(&id);
                        waiting.answered.insert(id, answer);
                        None
                    }
                    Some(id) if waiting.abandoned.remove(&id) => {
                        waiting.in_flight.remove(&id);
                        None
                    }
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
        Message::Vectors { id, .. }
        | Message::Scores { id, .. }
        | Message::Failed { id, .. }
        | Message::Blocks { id, .. } => Some(*id),
        Message::Hello { .. }
        | Message::Encode { .. }
        | Message::Rank { .. }
        | Message::Convert { .. }
        | Message::Bye => None,
    }
}
