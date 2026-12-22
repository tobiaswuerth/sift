use std::sync::mpsc;
use std::time::Duration;

use sift_encode::{CROWDED, Encoder, MOST_PENDING, Running, Urgency};
use sift_proto::message::Message;

use crate::{Tested, finished, greeting_then, joined, opened, ready, said};

#[test]
fn calls_past_the_queue_bound_are_refused_and_a_call_given_up_before_it_was_sent_is_never_sent() -> Tested {
    let (_folder, package) = opened(None)?;
    let (tell, heard) = mpsc::channel::<()>();
    let (address, server) = greeting_then(ready(&package), move |mut talk| {
        while let Some(message) = talk.hear()? {
            if matches!(message, Message::Encode { .. }) {
                tell.send(()).map_err(|error| error.to_string())?;
            }
            if matches!(message, Message::Bye) {
                break;
            }
        }
        Ok(talk.seen)
    })?;
    let worker = joined(&address, &package)?;
    let mut pending = Vec::new();
    let refused = loop {
        match worker.submit(vec![vec![1, 2]], Urgency::Bulk) {
            Ok(submitted) => pending.push(submitted),
            Err(fault) => break fault.to_string(),
        }
    };
    assert_eq!(refused, CROWDED);
    assert_eq!(pending.len(), MOST_PENDING);
    assert_eq!(worker.broken(), None);
    heard.recv()?;
    heard.recv()?;
    drop(pending);
    let late = said(worker.encode(vec![vec![1, 2]], Urgency::Within(Duration::ZERO)));
    assert_eq!(late.as_deref(), Some("the model worker did not answer within 0 ms"));
    assert_eq!(worker.broken(), None);
    drop(worker);
    finished(server)?;
    assert_eq!(heard.try_iter().count(), 0);
    Ok(())
}
