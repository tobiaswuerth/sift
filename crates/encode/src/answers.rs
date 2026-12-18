use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::text::told;
use sift_proto::message::Message;
use sift_proto::stream::receive;

pub(crate) const SILENT: &str = "the model worker ended without an answer: run it by hand to see why";

/// The answers of a worker link, matched to the calls in flight by their ids: several calls share the link, and each
/// caller waits for its own answer only.
#[derive(Default)]
pub(crate) struct Answers {
    held: Mutex<Waiting>,
    arrived: Condvar,
}

#[derive(Default)]
struct Waiting {
    asked: HashSet<u64>,
    answered: HashMap<u64, Message>,
    broken: Option<String>,
}

impl Answers {
    /// Registers a call before it is sent, or says why the link takes none.
    pub(crate) fn asking(&self, id: u64) -> Result<(), String> {
        let mut waiting = locked(&self.held);
        if let Some(reason) = &waiting.broken {
            return Err(reason.clone());
        }
        waiting.asked.insert(id);
        Ok(())
    }

    /// The answer to call `id`, waiting at most `most`; past it, the link counts as broken.
    pub(crate) fn answer(&self, id: u64, most: Duration) -> Result<Message, String> {
        let waiting = locked(&self.held);
        let pending = |waiting: &mut Waiting| !waiting.answered.contains_key(&id) && waiting.broken.is_none();
        let mut waiting = awaited(&self.arrived, waiting, most, pending);
        waiting.asked.remove(&id);
        if let Some(answer) = waiting.answered.remove(&id) {
            return Ok(answer);
        }
        let late = || format!("the model worker did not answer within {} ms: it is ended", most.as_millis());
        let reason = waiting.broken.get_or_insert_with(late).clone();
        drop(waiting);
        self.arrived.notify_all();
        Err(reason)
    }

    /// Waits at most `most` for the link to end, as a worker told to end ends it.
    pub(crate) fn ended(&self, most: Duration) {
        drop(awaited(&self.arrived, locked(&self.held), most, |waiting| waiting.broken.is_none()));
    }

    pub(crate) fn broken(&self) -> Option<String> {
        locked(&self.held).broken.clone()
    }

    /// Reads answers until the link ends or breaks; an answer to no call in flight breaks it.
    pub(crate) fn read(&self, from: &mut dyn Read) {
        loop {
            let heard = receive(from);
            let mut waiting = locked(&self.held);
            let fault = match heard {
                Ok(Some(answer)) => match answer {
                    Message::Vectors { id, .. } | Message::Scores { id, .. } | Message::Failed { id, .. }
                        if waiting.asked.contains(&id) =>
                    {
                        waiting.answered.insert(id, answer);
                        None
                    }
                    Message::Failed { id: 0, reason } => Some(reason),
                    _ => Some(
                        "the model worker answered a call it was not asked: use the same sift on both ends".to_owned(),
                    ),
                },
                Ok(None) => Some(SILENT.to_owned()),
                Err(error) => Some(told(error)),
            };
            let ended = fault.is_some() || waiting.broken.is_some();
            if let Some(reason) = fault {
                waiting.broken.get_or_insert(reason);
            }
            drop(waiting);
            self.arrived.notify_all();
            if ended {
                return;
            }
        }
    }
}
