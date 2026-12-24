use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::num::at;
use sift_proto::message::{Message, Model, Ticket, VERSION};
use sift_proto::reading::{PageMessage, PageText};

use crate::ends::Ends;
use crate::fault::WorkerFault;
use crate::link::{Limit, Receipt, SILENT};
use crate::role::Urgency;

const UNVECTORED: &str = "the model worker answered something else than vectors";
const UNSCORED: &str = "the model worker answered something else than scores";
const PAGELESS: &str = "the model worker answered something else than the text of a page";
const OTHER_MODEL: &str = "the worker runs another model than this one: give both the same model folder";

pub struct Greeting<'a> {
    pub model: ContentHash,
    pub token: &'a str,
    pub allowance: Option<u64>,
}

pub(crate) fn greet(ends: &Ends, greeting: &Greeting<'_>) -> Result<Model, WorkerFault> {
    let Greeting { model: expected, token, allowance } = *greeting;
    let hello = Message::Hello { version: VERSION, token: token.to_owned(), allowance };
    let answer = ends.link.ask(0, hello)?.answer(Limit { most: ends.link.patience(), giving_up: false })?;
    let Message::Ready(model) = answer else {
        let reason = if let Message::Failed { reason, .. } = answer { reason } else { SILENT.to_owned() };
        return Err(WorkerFault::Ended(reason));
    };
    if model.front == expected { Ok(model) } else { Err(refused(OTHER_MODEL)) }
}

fn declined(answer: &Message) -> Option<WorkerFault> {
    if let Message::Failed { reason, .. } = answer {
        return Some(WorkerFault::Ended(reason.clone()));
    }
    if let Message::Refused { reason, .. } = answer {
        return Some(WorkerFault::Refused(reason.clone()));
    }
    None
}

pub(crate) fn decoded(answer: &Message, count: usize) -> Result<Vec<Vec<f32>>, WorkerFault> {
    if let Some(fault) = declined(answer) {
        return Err(fault);
    }
    let Message::Vectors { width, values, .. } = answer else {
        return Err(refused(UNVECTORED));
    };
    let whole = *width > 0 && count.checked_mul(at(*width)) == Some(values.len());
    whole.then(|| values.chunks(at(*width)).map(<[f32]>::to_vec).collect()).ok_or_else(|| refused(UNVECTORED))
}

pub(crate) fn scored(answer: Message, count: usize) -> Result<Vec<f32>, WorkerFault> {
    if let Some(fault) = declined(&answer) {
        return Err(fault);
    }
    let Message::Scores { values, .. } = answer else {
        return Err(refused(UNSCORED));
    };
    if values.len() == count { Ok(values) } else { Err(refused(UNSCORED)) }
}

pub(crate) fn seen(answer: Message) -> Result<PageText, WorkerFault> {
    if let Some(fault) = declined(&answer) {
        return Err(fault);
    }
    if let Message::Page(PageMessage::Seen { seen, .. }) = answer { Ok(seen) } else { Err(refused(PAGELESS)) }
}

pub(crate) fn numbered(calls: &AtomicU64, urgency: Urgency) -> Ticket {
    let budget_ms = match urgency {
        Urgency::Bulk => 0,
        Urgency::Within(limit) => u32::try_from(limit.as_millis().max(1)).unwrap_or(u32::MAX),
    };
    let urgent = matches!(urgency, Urgency::Within(_));
    Ticket { id: calls.fetch_add(1, Ordering::Relaxed), urgent, budget_ms }
}

fn limit(patience: Duration, urgency: Urgency) -> Limit {
    match urgency {
        Urgency::Bulk => Limit { most: patience, giving_up: false },
        Urgency::Within(given) => Limit { most: given.min(patience), giving_up: true },
    }
}

fn end_worker(ends: &Ends) {
    if ends.link.broken().is_some() {
        ends.cut();
    }
}

pub(crate) fn send_request(ends: &Ends, id: u64, message: Message) -> Result<Receipt, WorkerFault> {
    let receipt = ends.link.ask(id, message);
    end_worker(ends);
    receipt
}

pub(crate) fn receive_answer(ends: &Ends, receipt: Receipt, urgency: Urgency) -> Result<Message, WorkerFault> {
    let answer = receipt.answer(limit(ends.link.patience(), urgency));
    end_worker(ends);
    answer
}

pub(crate) fn refused(reason: impl std::fmt::Display) -> WorkerFault {
    WorkerFault::Refused(reason.to_string())
}
