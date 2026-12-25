use std::collections::VecDeque;
use std::io::{self, Read};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::num::at;
use sift_core::time::{Clock, Deadline};
use sift_proto::bounds::most_call;
use sift_proto::message::{CALLS_AHEAD, Message, Model, Ticket};
use sift_proto::stream::receive_within;

use crate::session::Breakdown;
use crate::turns::{CallerLine, RunTurn};

pub const QUEUED: usize = CALLS_AHEAD;
const INBOX_LOOK: Duration = Duration::from_mins(15);
const UNHEARD_BYTES: u64 = 64 << 10;
const OVERRUN: &str = "ahead of their answers: use the same sift on both ends";
const UNASKABLE: &str = "only encode and rank are answered";

pub(crate) struct WorkerCall {
    pub(crate) call: Ticket,
    pub(crate) ranks: bool,
    pub(crate) rows: Vec<Vec<u32>>,
    pub(crate) until: Deadline,
}

pub(crate) enum HeardCall {
    WorkerCall(WorkerCall),
    Settled(Message),
}

pub(crate) struct Judge {
    most_rows: u32,
    most_tokens: u32,
    clock: Arc<dyn Clock>,
}

impl Judge {
    pub(crate) fn new(described: &Model, clock: &Arc<dyn Clock>) -> Self {
        let Model { most_rows, most_tokens, .. } = *described;
        Self { most_rows, most_tokens, clock: Arc::clone(clock) }
    }

    fn refusal(&self, rows: &[Vec<u32>]) -> Option<String> {
        let (count, longest) = (rows.len(), rows.iter().map(Vec::len).max().unwrap_or(0));
        let (most_rows, most) = (at(self.most_rows), at(self.most_tokens));
        if count > most_rows {
            let many = format!("a call of {count} rows is more than the {most_rows} this worker takes at once");
            return Some(format!("{many}: split it into smaller calls"));
        }
        (longest > most).then(|| Breakdown::Long { tokens: longest, most }.to_string())
    }

    fn judged(&self, message: Message) -> AwaitingCall {
        let (call, ranks, rows) = match message {
            Message::Encode { call, rows } => (call, false, rows),
            Message::Rank { call, pairs } => (call, true, pairs),
            Message::Hello { .. }
            | Message::Ready(_)
            | Message::Vectors { .. }
            | Message::Scores { .. }
            | Message::Failed { .. }
            | Message::Refused { .. }
            | Message::Convert { .. }
            | Message::Reading { .. }
            | Message::Part { .. }
            | Message::Readouts { .. }
            | Message::Draw { .. }
            | Message::Drawn { .. }
            | Message::Undrawn { .. }
            | Message::Page(_)
            | Message::Bye => {
                let settled = Message::Failed { id: 0, reason: UNASKABLE.to_owned() };
                return AwaitingCall { heard: HeardCall::Settled(settled), urgent: false };
            }
        };
        let urgent = call.urgent;
        if let Some(reason) = self.refusal(&rows) {
            return AwaitingCall { heard: HeardCall::Settled(Message::Refused { id: call.id, reason }), urgent };
        }
        let budget = Duration::from_millis(u64::from(call.budget_ms));
        let until = if budget.is_zero() { Deadline::never() } else { Deadline::within(self.clock.as_ref(), budget) };
        AwaitingCall { heard: HeardCall::WorkerCall(WorkerCall { call, ranks, rows, until }), urgent }
    }
}

struct AwaitingCall {
    heard: HeardCall,
    urgent: bool,
}

pub(crate) struct NextCall {
    pub(crate) heard: HeardCall,
    pub(crate) turn: Option<RunTurn>,
}

pub(crate) struct Calls {
    held: Mutex<Inbox>,
    changed: Condvar,
    line: CallerLine,
}

#[derive(Default)]
struct Inbox {
    urgent: VecDeque<AwaitingCall>,
    bulk: VecDeque<AwaitingCall>,
    read: bool,
    gone: bool,
    error: Option<io::Error>,
}

impl Inbox {
    fn idle(&self) -> bool {
        self.urgent.is_empty() && self.bulk.is_empty() && !self.read
    }

    fn break_off(&mut self, error: io::Error) {
        (self.read, self.error) = (true, Some(error));
    }

    fn take(&mut self, heard: io::Result<Option<AwaitingCall>>, line: &CallerLine) {
        match heard {
            Ok(None) => self.read = true,
            Ok(Some(_)) if self.urgent.len().saturating_add(self.bulk.len()) >= QUEUED => {
                let said = format!("the caller sent more than {QUEUED} calls {OVERRUN}");
                self.break_off(io::Error::new(io::ErrorKind::InvalidData, said));
            }
            Ok(Some(queued)) => {
                if let HeardCall::WorkerCall(asked) = &queued.heard {
                    line.hurry(&asked.call, asked.until);
                }
                let queue = if queued.urgent { &mut self.urgent } else { &mut self.bulk };
                queue.push_back(queued);
            }
            Err(error) => self.break_off(error),
        }
    }

    fn runnable(&self, clock: &dyn Clock) -> Option<&WorkerCall> {
        match &self.urgent.front().or_else(|| self.bulk.front())?.heard {
            HeardCall::WorkerCall(asked) => Some(asked).filter(|asked| !asked.until.passed(clock)),
            HeardCall::Settled(_) => None,
        }
    }

    fn pop(&mut self) -> Option<HeardCall> {
        self.urgent.pop_front().or_else(|| self.bulk.pop_front()).map(|queued| queued.heard)
    }
}

impl Calls {
    pub(crate) fn new(line: CallerLine) -> Self {
        Self { held: Mutex::default(), changed: Condvar::new(), line }
    }

    pub(crate) fn hear(&self, mut from: impl Read, judge: &Judge) {
        let most = most_call(judge.most_rows, judge.most_tokens);
        let parted = loop {
            let heard = receive_within(&mut from, most);
            let parted = matches!(heard, Ok(Some(Message::Bye)));
            let heard = heard.map(|heard| heard.filter(|_| !parted).map(|message| judge.judged(message)));
            let mut held = locked(&self.held);
            held.take(heard, &self.line);
            let stop = held.read || held.gone;
            drop(held);
            self.changed.notify_all();
            if stop {
                break parted;
            }
        };
        while parted
            && io::copy(&mut from.by_ref().take(UNHEARD_BYTES), &mut io::sink()).is_ok_and(|unheard| unheard > 0)
        {
        }
    }

    pub(crate) fn next(&self, clock: &dyn Clock) -> io::Result<Option<NextCall>> {
        let mut held = locked(&self.held);
        while held.idle() {
            held = awaited(&self.changed, held, INBOX_LOOK, |held| held.idle());
        }
        let mut turn = None;
        while let Some(asked) = held.runnable(clock).filter(|_| turn.is_none()) {
            self.line.join(&asked.call, asked.until);
            drop(held);
            turn = self.line.turn(clock);
            held = locked(&self.held);
        }
        let next = held.pop().map(|heard| NextCall { heard, turn });
        let error = if next.is_none() { held.error.take() } else { None };
        drop(held);
        error.map_or(Ok(next), Err)
    }

    pub(crate) fn leave(&self) {
        locked(&self.held).gone = true;
        self.changed.notify_all();
    }
}
