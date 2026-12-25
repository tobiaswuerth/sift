use std::io::{self, Read, Write};
use std::sync::Arc;

use sift_core::secret::same;
use sift_core::time::Clock;
use sift_proto::message::{Message, Model, VERSION};
use sift_proto::stream::{receive_within, send};
use sift_sched::pool::spawned;

pub use crate::inbox::QUEUED;
use crate::inbox::{Calls, HeardCall, Judge, NextCall, WorkerCall};
use crate::journal::Journal;
use crate::loaded::{Loaded, hurried};
use crate::session::Breakdown;
use crate::session::batches::CallDue;
use crate::turns::RunTurn;

const MOST_GREETING: u64 = 4 << 10;
pub const MOST_TOKEN: usize = 1 << 10;
const REFUSED: &str = "the greeting names another protocol version or a wrong token: use the same sift on both ends \
                       and the token the worker was started with";
const OVERDUE: &str = "the time given to this call had passed before its turn came: ask again, or give it more time";
pub(crate) const BROKEN: &str =
    "the model failed on this call: the log of the model worker on its own machine says why";

#[derive(Clone, Copy)]
pub struct ModelServing<'a> {
    pub model: &'a Loaded,
    pub described: &'a Model,
    pub clock: &'a Arc<dyn Clock>,
    pub journal: Option<&'a Journal>,
}

pub(crate) fn greeted(token: &str, from: &mut impl Read, to: &mut dyn Write) -> io::Result<bool> {
    let known = receive_within(from, MOST_GREETING)?.is_some_and(|hello| {
        matches!(hello, Message::Hello { version, token: given, .. } if version == VERSION && same(&given, token))
    });
    if !known {
        send(to, &Message::Failed { id: 0, reason: REFUSED.to_owned() })?;
    }
    Ok(known)
}

pub(crate) fn unanswered(journal: Option<&Journal>, error: &Breakdown) -> impl Fn(u64) -> Message {
    let (harmless, said) = (error.harmless(), error.to_string());
    let reason = match journal.filter(|_| !harmless) {
        Some(journal) => {
            journal.note_run(&format!("a call was not answered: {said}"));
            BROKEN.to_owned()
        }
        None => said,
    };
    move |id| {
        let reason = reason.clone();
        if harmless { Message::Refused { id, reason } } else { Message::Failed { id, reason } }
    }
}

impl ModelServing<'_> {
    pub fn serve(self, token: &str, mut from: impl Read + Send + 'static, to: &mut dyn Write) -> io::Result<()> {
        if greeted(token, &mut from, to)? { self.answer(from, to) } else { Ok(()) }
    }

    pub(crate) fn answer(self, from: impl Read + Send + 'static, to: &mut dyn Write) -> io::Result<()> {
        send(to, &Message::Ready(self.described.clone()))?;
        let calls = Arc::new(Calls::new(self.model.line()));
        let (hearing, judge) = (Arc::clone(&calls), Judge::new(self.described, self.clock));
        let running = spawned("sift-model-calls", move || hearing.hear(from, &judge))?;
        drop(running);
        let done = self.answer_each(&calls, to);
        calls.leave();
        done
    }

    fn answer_each(self, calls: &Calls, to: &mut dyn Write) -> io::Result<()> {
        while let Some(NextCall { heard, turn }) = calls.next(self.clock.as_ref())? {
            let answer = match (heard, turn) {
                (HeardCall::Settled(answer), _) => answer,
                (HeardCall::WorkerCall(asked), Some(turn)) => self.answered(&asked, turn),
                (HeardCall::WorkerCall(asked), None) => {
                    Message::Refused { id: asked.call.id, reason: OVERDUE.to_owned() }
                }
            };
            send(to, &answer)?;
        }
        Ok(())
    }

    fn answered(self, asked: &WorkerCall, turn: RunTurn) -> Message {
        let WorkerCall { call, ranks, rows, until } = asked;
        let model = hurried(self.model, CallDue { clock: Arc::clone(self.clock), until: *until });
        let (id, width) = (call.id, self.described.width);
        let answered = if *ranks {
            model.score(rows).map(|values| Message::Scores { id, values })
        } else {
            model.embed(rows).map(|values| Message::Vectors { id, width, values })
        };
        drop(turn);
        answered.unwrap_or_else(|error| unanswered(self.journal, &error)(id))
    }
}
