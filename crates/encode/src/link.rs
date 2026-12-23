use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, Read, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::text::told;
use sift_core::time::{Clock, Moment};
use sift_proto::message::Message;
use sift_proto::stream::{frame, receive};

use crate::WorkerFault;
use crate::underway::Underway;

pub(crate) const SILENT: &str = "the model worker ended without an answer: run it by hand to see why";
const UNASKED: &str = "the model worker answered a call it was not asked: use the same sift on both ends";
const LAST_WORDS: Duration = Duration::from_secs(1);
const LINK_IDLE: Duration = Duration::from_secs(60);
pub const MOST_PENDING: usize = 64;
pub const CROWDED: &str = "the model worker has too many calls waiting: try again when it has answered some";

#[derive(Clone)]
pub struct WorkerPatience {
    pub clock: Arc<dyn Clock>,
    pub most: Duration,
}

pub(crate) struct Link {
    held: Mutex<Waiting>,
    changed: Condvar,
    patience: WorkerPatience,
}

struct Queued {
    message: Message,
    id: Option<u64>,
}

#[derive(Default)]
struct Waiting {
    urgent: VecDeque<Queued>,
    bulk: VecDeque<Queued>,
    asked: HashSet<u64>,
    underway: Underway,
    abandoned: HashSet<u64>,
    answered: HashMap<u64, Message>,
    broken: Option<String>,
    leaving: bool,
}

enum Next {
    Send(Message),
    Flush,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flushing {
    Clean,
    Owed,
}

impl Waiting {
    fn enqueue(&mut self, message: Message, id: Option<u64>) {
        let bulk = matches!(
            &message,
            Message::Encode { call, .. } | Message::Rank { call, .. } | Message::Convert { call, .. } if !call.urgent
        );
        let queued = Queued { message, id };
        if bulk {
            self.bulk.push_back(queued);
        } else {
            self.urgent.push_back(queued);
        }
    }

    fn urgent_due(&self) -> bool {
        !self.urgent.is_empty() && self.underway.roomy()
    }

    fn bulk_due(&self) -> bool {
        !self.bulk.is_empty() && self.underway.roomy_for_a_batch()
    }

    fn due(&self) -> bool {
        self.urgent_due() || self.bulk_due()
    }

    fn pop(&mut self, now: Moment) -> Option<Message> {
        if self.urgent_due() {
            let queued = self.urgent.pop_front()?;
            queued.id.iter().for_each(|id| self.underway.send(*id, now));
            return Some(queued.message);
        }
        if self.bulk_due() {
            let batch = self.bulk.pop_front()?;
            batch.id.iter().for_each(|id| self.underway.send_batch(*id, now));
            return Some(batch.message);
        }
        None
    }

    fn withdraw(&mut self, id: u64) -> bool {
        withdrawn(&mut self.urgent, id) || withdrawn(&mut self.bulk, id)
    }

    fn full(&self) -> bool {
        let queued = self.urgent.len().saturating_add(self.bulk.len());
        let held = [queued, self.asked.len(), self.abandoned.len(), self.answered.len()];
        held.into_iter().max().unwrap_or(0) >= MOST_PENDING
    }

    fn file(&mut self, answer: Message, now: Moment) -> Option<String> {
        let spent = if let Message::Failed { reason, .. } = &answer { Some(reason.clone()) } else { None };
        match called(&answer) {
            Some(id) if self.asked.contains(&id) => {
                self.underway.land(id, now);
                self.answered.insert(id, answer);
                spent
            }
            Some(id) if self.abandoned.remove(&id) => {
                self.underway.land(id, now);
                spent
            }
            Some(0) if spent.is_some() => spent,
            _ => Some(UNASKED.to_owned()),
        }
    }
}

fn withdrawn(queue: &mut VecDeque<Queued>, id: u64) -> bool {
    queue.iter().position(|queued| queued.id == Some(id)).and_then(|place| queue.remove(place)).is_some()
}

#[derive(Clone, Copy)]
pub(crate) struct Limit {
    pub(crate) most: Duration,
    pub(crate) giving_up: bool,
}

pub(crate) struct Receipt {
    link: Arc<Link>,
    id: u64,
}

impl Receipt {
    pub(crate) fn answer(self, wait: Limit) -> Result<Message, WorkerFault> {
        let (link, id) = (&self.link, self.id);
        let Limit { most, giving_up } = wait;
        let mut waiting = awaited(&link.changed, locked(&link.held), most, unanswered(id));
        if let Some(answer) = waiting.answered.remove(&id) {
            waiting.asked.remove(&id);
            return Ok(answer);
        }
        if giving_up && waiting.broken.is_none() {
            return Err(WorkerFault::Late(most));
        }
        let reason = waiting.broken.get_or_insert_with(|| overdue(most)).clone();
        drop(waiting);
        link.changed.notify_all();
        Err(WorkerFault::Ended(reason))
    }

    pub(crate) fn arrived(&self, patience: Duration) -> bool {
        let waiting = awaited(&self.link.changed, locked(&self.link.held), patience, unanswered(self.id));
        waiting.answered.contains_key(&self.id) || waiting.broken.is_some()
    }
}

fn unanswered(id: u64) -> impl Fn(&mut Waiting) -> bool {
    move |held| !held.answered.contains_key(&id) && held.broken.is_none()
}

impl Drop for Receipt {
    fn drop(&mut self) {
        let mut waiting = locked(&self.link.held);
        if !waiting.asked.remove(&self.id) {
            return;
        }
        let settled = waiting.answered.remove(&self.id).is_some() || waiting.withdraw(self.id);
        if !settled {
            waiting.abandoned.insert(self.id);
        }
    }
}

impl Link {
    pub(crate) fn new(patience: WorkerPatience) -> Self {
        Self { held: Mutex::default(), changed: Condvar::new(), patience }
    }

    pub(crate) const fn patience(&self) -> Duration {
        self.patience.most
    }

    pub(crate) fn ask(self: &Arc<Self>, id: u64, message: Message) -> Result<Receipt, WorkerFault> {
        let mut waiting = locked(&self.held);
        if waiting.underway.silent_for(self.patience.clock.now()) >= self.patience.most {
            waiting.broken.get_or_insert_with(|| overdue(self.patience.most));
        }
        if let Some(reason) = waiting.broken.clone() {
            drop(waiting);
            self.changed.notify_all();
            return Err(WorkerFault::Ended(reason));
        }
        if waiting.full() {
            return Err(WorkerFault::Refused(CROWDED.to_owned()));
        }
        waiting.asked.insert(id);
        waiting.enqueue(message, Some(id));
        drop(waiting);
        self.changed.notify_all();
        Ok(Receipt { link: Arc::clone(self), id })
    }

    pub(crate) fn close(&self) {
        let mut waiting = locked(&self.held);
        waiting.leaving = true;
        waiting.enqueue(Message::Bye, None);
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
        let mut flushing = Flushing::Clean;
        while let Some(next) = self.next(flushing) {
            let outcome = match next {
                Next::Send(message) => frame(to, &message).map(|()| Flushing::Owed),
                Next::Flush => to.flush().map(|()| Flushing::Clean),
            };
            match outcome {
                Ok(now) => flushing = now,
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
                    self.await_end(LAST_WORDS);
                    return self.end(SILENT.to_owned());
                }
                Err(error) => return self.end(untold(error)),
            }
        }
    }

    fn next(&self, flushing: Flushing) -> Option<Next> {
        let mut waiting = locked(&self.held);
        loop {
            if flushing == Flushing::Owed && (waiting.broken.is_some() || !waiting.due()) {
                return Some(Next::Flush);
            }
            if waiting.broken.is_some() || (waiting.leaving && !waiting.due()) {
                return None;
            }
            if let Some(message) = waiting.pop(self.patience.clock.now()) {
                drop(waiting);
                self.changed.notify_all();
                return Some(Next::Send(message));
            }
            waiting = awaited(&self.changed, waiting, LINK_IDLE, |held| !held.due() && held.broken.is_none());
        }
    }

    pub(crate) fn read(&self, from: &mut dyn Read) {
        loop {
            let heard = receive(from);
            let mut waiting = locked(&self.held);
            let fault = match heard {
                Ok(None | Some(Message::Bye)) => Some(SILENT.to_owned()),
                Ok(Some(answer)) => waiting.file(answer, self.patience.clock.now()),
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
        | Message::Refused { id, .. }
        | Message::Readouts { id, .. }
        | Message::Drawn { id, .. }
        | Message::Undrawn { id, .. } => Some(*id),
        Message::Hello { .. }
        | Message::Encode { .. }
        | Message::Rank { .. }
        | Message::Convert { .. }
        | Message::Draw { .. }
        | Message::Bye => None,
    }
}

fn overdue(most: Duration) -> String {
    format!("{}: it is ended", WorkerFault::Late(most))
}

fn untold(error: io::Error) -> String {
    format!("the model worker could not be told: {}", told(error))
}
