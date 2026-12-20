use std::sync::mpsc;
use std::time::Duration;

use sift_encode::{CROWDED, Encoder, MOST_PENDING, Running, Urgency};
use sift_proto::message::Message;

use crate::{Tested, finished, greeting_then, joined, opened, ready, said};

#[test]
fn calls_past_the_queue_bound_are_refused_while_the_worker_stays_open() -> Tested {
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
    let mut late = 0_usize;
    loop {
        let answer = worker.encode(vec![vec![1, 2]], Urgency::Within(Duration::ZERO));
        let Some(reason) = said(answer) else { return Err("a call past the bound was answered".into()) };
        if reason == CROWDED {
            break;
        }
        assert_eq!(reason, "the model worker did not answer within 0 ms");
        heard.recv_timeout(Duration::from_secs(20)).map_err(|error| error.to_string())?;
        late = late.saturating_add(1);
    }
    assert_eq!(late, MOST_PENDING);
    assert_eq!(worker.broken(), None);
    drop(worker);
    finished(server)?;
    Ok(())
}
