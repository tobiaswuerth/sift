use std::io;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{Asker, awaited, locked};
use sift_engine::call::{Call, Wait};

use crate::wire::rpc::{Id, ProgressToken, progressed};

const MOST_FLIGHT: usize = 16;
const MOST_RUNNING: usize = 64;
pub(crate) const ENGINE_STARTS: &str = "waiting for the engine to start";

pub(crate) const AT_WORK: &str = "at work";

pub(crate) const fn work(call: &Call) -> &'static str {
    let Call::Sync(syncing) = call else { return AT_WORK };
    match syncing.wait {
        Wait::Nothing => "waiting for the sync to start",
        Wait::Words => "waiting for the sync to index the words",
        Wait::Meaning => "waiting for the sync to encode the passages",
        Wait::Pages => "waiting for the sync to read the pages",
    }
}

pub(crate) struct CallCard {
    pub(crate) id: Id,
    pub(crate) token: Option<ProgressToken>,
    pub(crate) work: &'static str,
    pub(crate) asker: Asker,
}

struct OpenCall {
    ticket: u64,
    card: CallCard,
    beats: u64,
    answering: bool,
}

#[derive(Default)]
struct OpenCalls {
    calls: Vec<OpenCall>,
    running: usize,
    issued: u64,
    ticking: bool,
}

pub(crate) enum Admission {
    Admitted(u64),
    Full,
    Crowded,
}

#[derive(Default)]
pub(crate) struct Flight {
    board: Mutex<OpenCalls>,
    landed: Condvar,
    broken: Mutex<Option<io::Error>>,
}

impl Flight {
    pub(crate) fn admitted(&self, card: CallCard) -> Admission {
        let mut board = locked(&self.board);
        if board.calls.len() >= MOST_FLIGHT {
            return Admission::Full;
        }
        if board.running >= MOST_RUNNING {
            return Admission::Crowded;
        }
        board.running = board.running.saturating_add(1);
        board.issued = board.issued.saturating_add(1);
        let ticket = board.issued;
        board.calls.push(OpenCall { ticket, card, beats: 0, answering: false });
        Admission::Admitted(ticket)
    }

    pub(crate) fn cancel(&self, id: &Id) {
        let mut board = locked(&self.board);
        for out in board.calls.extract_if(.., |out| !out.answering && out.card.id == *id) {
            out.card.asker.leave();
        }
        drop(board);
        self.landed.notify_all();
    }

    pub(crate) fn unticked(&self) -> bool {
        let mut board = locked(&self.board);
        let wanted = !board.ticking && board.calls.iter().any(|out| out.card.token.is_some());
        board.ticking = board.ticking || wanted;
        wanted
    }

    pub(crate) fn beats(&self, instead: Option<&str>) -> Option<Vec<String>> {
        let mut board = locked(&self.board);
        let mut due = Vec::new();
        for out in board.calls.iter_mut().filter(|out| !out.answering) {
            let Some(token) = &out.card.token else { continue };
            out.beats = out.beats.saturating_add(1);
            due.push(progressed(token, out.beats, instead.unwrap_or(out.card.work)));
        }
        board.ticking = !due.is_empty();
        board.ticking.then_some(due)
    }

    pub(crate) fn answering(&self, ticket: u64) -> bool {
        let mut board = locked(&self.board);
        let Some(out) = board.calls.iter_mut().find(|out| out.ticket == ticket) else { return false };
        out.answering = true;
        true
    }

    pub(crate) fn land(&self, ticket: u64) {
        let mut board = locked(&self.board);
        board.calls.retain(|out| out.ticket != ticket);
        board.running = board.running.saturating_sub(1);
        drop(board);
        self.landed.notify_all();
    }

    pub(crate) fn closed(&self, drain: Duration) -> usize {
        let board = locked(&self.board);
        let mut board = awaited(&self.landed, board, drain, |board| !board.calls.is_empty());
        let open = board.calls.len();
        board.calls.clear();
        open
    }

    pub(crate) fn fail(&self, error: io::Error) {
        locked(&self.broken).get_or_insert(error);
    }

    pub(crate) fn broke(&self) -> Option<io::Error> {
        locked(&self.broken).take()
    }
}
