use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::{Clock, Deadline};
use sift_proto::message::Ticket;

const LINE_LOOK: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct InLine {
    bulk: bool,
    number: u64,
}

#[derive(Clone, Copy)]
struct TurnPlace {
    in_line: InLine,
    until: Deadline,
}

#[derive(Default)]
struct WaitingLine {
    waiting: BTreeMap<u64, TurnPlace>,
    running: bool,
    next: u64,
}

impl WaitingLine {
    const fn number(&mut self) -> u64 {
        let number = self.next;
        self.next = number.saturating_add(1);
        number
    }

    fn place(&mut self, caller: u64, call: &Ticket, until: Deadline) {
        let in_line = InLine { bulk: !call.urgent, number: self.number() };
        self.waiting.insert(caller, TurnPlace { in_line, until });
    }

    fn due(&self, caller: u64) -> bool {
        let first = self.waiting.iter().min_by_key(|(_, place)| place.in_line);
        !self.running && first.is_some_and(|(first, _)| *first == caller)
    }
}

#[derive(Default)]
pub(crate) struct Turns {
    line: Mutex<WaitingLine>,
    changed: Condvar,
}

pub struct CallerLine {
    turns: Arc<Turns>,
    caller: u64,
}

pub struct RunTurn {
    turns: Arc<Turns>,
}

impl CallerLine {
    pub(crate) fn of(turns: &Arc<Turns>) -> Self {
        let caller = locked(&turns.line).number();
        Self { turns: Arc::clone(turns), caller }
    }

    pub fn join(&self, call: &Ticket, until: Deadline) {
        locked(&self.turns.line).place(self.caller, call, until);
    }

    pub(crate) fn hurry(&self, call: &Ticket, until: Deadline) {
        let mut line = locked(&self.turns.line);
        if call.urgent && line.waiting.get(&self.caller).is_some_and(|place| place.in_line.bulk) {
            line.place(self.caller, call, until);
        }
    }

    #[must_use]
    pub fn turn(&self, clock: &dyn Clock) -> Option<RunTurn> {
        let mut line = locked(&self.turns.line);
        while line.waiting.get(&self.caller).is_some_and(|place| !place.until.passed(clock)) {
            if line.due(self.caller) {
                line.waiting.remove(&self.caller);
                line.running = true;
                return Some(RunTurn { turns: Arc::clone(&self.turns) });
            }
            line = awaited(&self.turns.changed, line, LINE_LOOK, |line| !line.due(self.caller));
        }
        line.waiting.remove(&self.caller);
        drop(line);
        self.turns.changed.notify_all();
        None
    }
}

impl Drop for RunTurn {
    fn drop(&mut self) {
        locked(&self.turns.line).running = false;
        self.turns.changed.notify_all();
    }
}
