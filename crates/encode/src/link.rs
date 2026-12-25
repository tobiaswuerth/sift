use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, Read, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::num::at;
use sift_core::text::told;
use sift_core::time::{Clock, Moment};
use sift_proto::message::{Message, Model, ModelWork};
use sift_proto::reading::{PageAtWork, PageMessage};
use sift_proto::stream::{frame, receive};

use crate::WorkerFault;
use crate::underway::{Lane, Rooms, Underway};

pub(crate) const SILENT: &str = "the model worker ended without an answer: run it by hand to see why";
const UNASKED: &str = "the model worker answered a call it was not asked: use the same sift on both ends";
const FELL_SILENT: &str = "it fell silent";
const LAST_WORDS: Duration = Duration::from_secs(1);
const LINK_IDLE: Duration = Duration::from_secs(60);
const LANES: [Lane; 2] = [Lane::Urgent, Lane::Bulk];
const ROUNDS_HELD: usize = 2;
pub const MOST_PENDING: usize = 64;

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
    asked: HashMap<u64, Option<Message>>,
    batches: HashSet<u64>,
    underway: Underway,
    rooms: Rooms,
    broken: Option<String>,
    leaving: bool,
    signed: bool,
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
        let queue = if lane(&message) == Lane::Bulk { &mut self.bulk } else { &mut self.urgent };
        queue.push_back(Queued { message, id });
    }

    fn admit(&mut self, id: u64, message: Message) -> bool {
        let batch = lane(&message) == Lane::Bulk;
        let batches = self.batches.len();
        let held = if batch { batches } else { self.asked.len().saturating_sub(batches) };
        let most = match self.rooms {
            Rooms::Calls => MOST_PENDING,
            Rooms::Pages { places, .. } => places.saturating_mul(ROUNDS_HELD).min(MOST_PENDING),
        };
        if held >= most {
            return false;
        }
        self.asked.insert(id, None);
        if batch {
            self.batches.insert(id);
        }
        self.enqueue(message, Some(id));
        true
    }

    fn forget(&mut self, id: u64) {
        self.batches.remove(&id);
        self.asked.remove(&id);
    }

    fn outlasted(&mut self, patience: &WorkerPatience) -> bool {
        if self.underway.silent_for(patience.clock.now()) >= patience.most {
            self.broken.get_or_insert_with(|| overdue(patience.most));
        }
        self.broken.is_some()
    }

    fn due_in(&self, lane: Lane) -> bool {
        let queue = if lane == Lane::Urgent { &self.urgent } else { &self.bulk };
        !queue.is_empty() && self.underway.roomy(self.rooms, lane)
    }

    fn due(&self) -> bool {
        self.signed || self.underway.unwanted().is_some() || LANES.into_iter().any(|lane| self.due_in(lane))
    }

    fn pop(&mut self, now: Moment) -> Option<Message> {
        if std::mem::take(&mut self.signed) {
            return Some(Message::Page(PageMessage::Heard));
        }
        if let Some(id) = self.underway.next_unwanted() {
            return Some(Message::Page(PageMessage::TakeBack { id }));
        }
        let lane = LANES.into_iter().find(|lane| self.due_in(*lane))?;
        let queue = if lane == Lane::Urgent { &mut self.urgent } else { &mut self.bulk };
        let Queued { message, id } = queue.pop_front()?;
        if let Some(id) = id {
            self.underway.send(id, lane, now);
        }
        Some(message)
    }

    fn withdraw(&mut self, id: u64) {
        self.urgent.retain(|queued| queued.id != Some(id));
        self.bulk.retain(|queued| queued.id != Some(id));
    }

    fn sign(&mut self, pages: &[PageAtWork], now: Moment) -> Option<String> {
        let known = self.underway.sign(pages, self.rooms, now);
        self.signed |= known;
        (!known).then(|| UNASKED.to_owned())
    }

    fn file(&mut self, answer: Message, now: Moment) -> Option<String> {
        if let Message::Page(PageMessage::Alive { pages }) = &answer {
            return self.sign(pages, now);
        }
        if let Message::Ready(Model { work: ModelWork::Reads(places), most_tokens, .. }) = &answer {
            self.rooms = Rooms::Pages { places: at(places.count), most_tokens: *most_tokens };
        }
        let spent = if let Message::Failed { reason, .. } = &answer { Some(reason.clone()) } else { None };
        match called(&answer) {
            Some(id) if self.asked.get(&id).is_some_and(Option::is_none) => {
                self.underway.land(id, now);
                self.asked.insert(id, Some(answer));
                spent
            }
            Some(id) if self.underway.holds(id) => {
                self.underway.land(id, now);
                spent
            }
            Some(0) if spent.is_some() => spent,
            _ => Some(UNASKED.to_owned()),
        }
    }
}

const fn lane(message: &Message) -> Lane {
    let batch = matches!(message, Message::Encode { call, .. } | Message::Rank { call, .. } if !call.urgent);
    if batch || matches!(message, Message::Page(_)) { Lane::Bulk } else { Lane::Urgent }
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
        if let Some(answer) = waiting.asked.get_mut(&id).and_then(Option::take) {
            waiting.forget(id);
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
        let link = &self.link;
        let mut waiting = awaited(&link.changed, locked(&link.held), patience, unanswered(self.id));
        if answered(&waiting, self.id) {
            return true;
        }
        let ended = waiting.outlasted(&link.patience);
        drop(waiting);
        if ended {
            link.changed.notify_all();
        }
        ended
    }
}

fn answered(held: &Waiting, id: u64) -> bool {
    held.asked.get(&id).is_some_and(Option::is_some)
}

fn unanswered(id: u64) -> impl Fn(&mut Waiting) -> bool {
    move |held| !answered(held, id) && held.broken.is_none()
}

impl Drop for Receipt {
    fn drop(&mut self) {
        let mut waiting = locked(&self.link.held);
        waiting.forget(self.id);
        waiting.withdraw(self.id);
        if waiting.rooms != Rooms::Calls {
            waiting.underway.take_back(self.id);
            drop(waiting);
            self.link.changed.notify_all();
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

    pub(crate) fn at_work(&self) -> Vec<PageAtWork> {
        locked(&self.held).underway.at_work()
    }

    pub(crate) fn ask(self: &Arc<Self>, id: u64, message: Message) -> Result<Receipt, WorkerFault> {
        let mut waiting = locked(&self.held);
        waiting.outlasted(&self.patience);
        if let Some(reason) = waiting.broken.clone() {
            drop(waiting);
            self.changed.notify_all();
            return Err(WorkerFault::Ended(reason));
        }
        if !waiting.admit(id, message) {
            return Err(WorkerFault::Crowded);
        }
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
        let mut dispatch = Dispatch { link: self, flushing: Flushing::Clean };
        while let Some(next) = dispatch.next() {
            let outcome = match next {
                Next::Send(message) => frame(to, &message).map(|()| Flushing::Owed),
                Next::Flush => to.flush().map(|()| Flushing::Clean),
            };
            match outcome {
                Ok(now) => dispatch.flushing = now,
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
                    self.await_end(LAST_WORDS);
                    return self.end(SILENT.to_owned());
                }
                Err(error) => return self.end(untold(error)),
            }
        }
    }

    pub(crate) fn read(&self, from: &mut dyn Read, parting: &dyn Fn() -> Option<String>) {
        loop {
            let heard = receive(from);
            let left = if matches!(heard, Ok(None)) { parting() } else { None };
            let mut waiting = locked(&self.held);
            let fault = match heard {
                Ok(None | Some(Message::Bye)) => Some(left.unwrap_or_else(|| SILENT.to_owned())),
                Ok(Some(answer)) => waiting.file(answer, self.patience.clock.now()),
                Err(error) => Some(unheard(error)),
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

struct Dispatch<'a> {
    link: &'a Link,
    flushing: Flushing,
}

impl Dispatch<'_> {
    fn next(&self) -> Option<Next> {
        let Link { held, changed, patience } = self.link;
        let mut waiting = locked(held);
        loop {
            if self.flushing == Flushing::Owed && (waiting.broken.is_some() || !waiting.due()) {
                return Some(Next::Flush);
            }
            if waiting.broken.is_some() || (waiting.leaving && !waiting.due()) {
                return None;
            }
            if let Some(message) = waiting.pop(patience.clock.now()) {
                drop(waiting);
                changed.notify_all();
                return Some(Next::Send(message));
            }
            waiting = awaited(changed, waiting, LINK_IDLE, |state| !state.due() && state.broken.is_none());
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
        | Message::Reading { id, .. }
        | Message::Part { id, .. }
        | Message::Readouts { id, .. }
        | Message::Drawn { id, .. }
        | Message::Undrawn { id, .. }
        | Message::Page(PageMessage::Seen { id, .. }) => Some(*id),
        Message::Hello { .. }
        | Message::Encode { .. }
        | Message::Rank { .. }
        | Message::Convert { .. }
        | Message::Draw { .. }
        | Message::Page(
            PageMessage::Look { .. } | PageMessage::Alive { .. } | PageMessage::TakeBack { .. } | PageMessage::Heard,
        )
        | Message::Bye => None,
    }
}

fn overdue(most: Duration) -> String {
    format!("{}: it is ended", WorkerFault::Late(most))
}

fn unheard(error: io::Error) -> String {
    let cause = if error.kind() == io::ErrorKind::TimedOut { FELL_SILENT.to_owned() } else { told(error) };
    format!(
        "the link to the model worker broke off ({cause}): ask again, and run the worker by hand if it breaks off again"
    )
}

fn untold(error: io::Error) -> String {
    format!("the model worker could not be told: {}", told(error))
}
