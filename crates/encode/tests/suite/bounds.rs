use std::sync::mpsc;
use std::time::Duration;

use sift_encode::{CROWDED, Encoder, MOST_PENDING, MOST_SENT, Running, Urgency};
use sift_proto::message::Message;

use crate::scripted::{answer, shot};
use crate::{PATIENCE, Tested, finished, greeting_then, joined, opened, ready, said};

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

fn asked_row(message: &Message) -> Option<u32> {
    let Message::Encode { rows, .. } = message else { return None };
    rows.first()?.first().copied()
}

#[test]
fn calls_past_what_a_worker_holds_wait_here_where_they_can_still_be_withdrawn() -> Tested {
    let (_folder, package) = opened(None)?;
    let (tell, heard) = mpsc::channel::<()>();
    let (go, told) = mpsc::channel::<()>();
    let (address, server) = greeting_then(ready(&package), move |mut talk| {
        let shots = (0..MOST_SENT).map(|_| shot(&mut talk)).collect::<Result<Vec<_>, _>>()?;
        tell.send(()).map_err(|error| error.to_string())?;
        told.recv().map_err(|error| error.to_string())?;
        shots.iter().try_for_each(|asked| answer(&mut talk, asked))?;
        let waiting = shot(&mut talk)?;
        answer(&mut talk, &waiting)?;
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    let ask = |row: u32| worker.submit(vec![vec![row]], Urgency::Within(PATIENCE));
    let sent = (0..u32::try_from(MOST_SENT)?).map(ask).collect::<Result<Vec<_>, _>>()?;
    heard.recv()?;
    let batch = worker.submit(vec![vec![40]], Urgency::Bulk)?;
    let (withdrawn, waiting) = (ask(20)?, ask(30)?);
    assert!(!batch.arrived(Duration::ZERO));
    drop((batch, withdrawn));
    go.send(())?;
    for submitted in sent {
        submitted.finish()?;
    }
    waiting.finish()?;
    assert_eq!(worker.broken(), None);
    drop(worker);
    let rows: Vec<_> = finished(server)?.iter().filter_map(asked_row).collect();
    assert_eq!(rows, [0, 1, 2, 3, 4, 5, 6, 7, 30]);
    Ok(())
}
