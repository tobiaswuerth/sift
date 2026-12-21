use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::num::at;
use sift_proto::message::{Message, Ticket};

use crate::WorkerFault;
use crate::link::Limit;
use crate::role::{Urgency, whole};

use super::{Ends, refused};

pub(super) fn decoded(answer: &Message, count: usize, model_width: u32) -> Result<Vec<Vec<f32>>, WorkerFault> {
    if let Message::Failed { reason, .. } = answer {
        return Err(WorkerFault::Refused(reason.clone()));
    }
    let Message::Vectors { width, values, .. } = answer else {
        return Err(refused("the model worker answered something else than vectors"));
    };
    let some = *width > 0 && count.checked_mul(at(*width)) == Some(values.len());
    let vectors = some
        .then(|| values.chunks(at(*width)).map(<[f32]>::to_vec).collect())
        .ok_or_else(|| refused("the model worker answered something else than vectors"))?;
    whole(count, model_width, Ok(vectors))
}

pub(super) fn numbered(calls: &AtomicU64, urgency: Urgency) -> Ticket {
    let budget_ms = match urgency {
        Urgency::Bulk => 0,
        Urgency::Within(limit) => u32::try_from(limit.as_millis()).unwrap_or(u32::MAX),
    };
    Ticket { id: calls.fetch_add(1, Ordering::Relaxed), urgent: budget_ms > 0, budget_ms }
}

fn limit(patience: Duration, urgency: Urgency) -> Limit {
    match urgency {
        Urgency::Bulk => Limit { most: patience, giving_up: false },
        Urgency::Within(given) => Limit { most: given.min(patience), giving_up: true },
    }
}

fn end_worker(ends: &Ends) {
    if ends.link.broken().is_some() {
        ends.end(Duration::ZERO);
    }
}

pub(super) fn asked(
    ends: &Ends,
    patience: Duration,
    id: u64,
    message: Message,
    urgency: Urgency,
) -> Result<Message, WorkerFault> {
    let answer = ends.link.call(id, message, limit(patience, urgency));
    end_worker(ends);
    answer
}

pub(super) fn send_request(ends: &Ends, id: u64, message: Message) -> Result<(), WorkerFault> {
    let result = ends.link.send(id, message);
    end_worker(ends);
    result
}

pub(super) fn receive_answer(
    ends: &Ends,
    patience: Duration,
    id: u64,
    urgency: Urgency,
) -> Result<Message, WorkerFault> {
    let answer = ends.link.await_answer(id, limit(patience, urgency));
    end_worker(ends);
    answer
}
