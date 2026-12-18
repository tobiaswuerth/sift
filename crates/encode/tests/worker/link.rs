use std::io;
use std::sync::mpsc;
use std::time::Duration;

use sift_encode::worker::Worker;
use sift_encode::{Encoder, Urgency};
use sift_proto::message::Message;

use crate::{TOKEN, Talk, Tested, finished, greeting_then, joined, opened, ready, remote};

const UNASKED: &str = "the model worker answered a call it was not asked: use the same sift on both ends";

/// One vector per row, `[call id, first token, 0]`, so a caller can tell its own answer from another's.
fn marked(id: u64, rows: &[Vec<u32>]) -> Result<Vec<f32>, String> {
    let mut values = Vec::new();
    for row in rows {
        let first = row.first().ok_or("an empty row")?;
        let small = |number: u64| u16::try_from(number).map(f32::from).map_err(|error| error.to_string());
        values.extend([small(id)?, small(u64::from(*first))?, 0.0]);
    }
    Ok(values)
}

fn marks_of(vectors: &[Vec<f32>], rows: &[Vec<u32>]) -> Option<f32> {
    let id = vectors.first()?.first().copied()?;
    let own = vectors.len() == rows.len()
        && vectors.iter().zip(rows).all(|(vector, row)| {
            let first = row.first().and_then(|first| u16::try_from(*first).ok());
            vector.first() == Some(&id) && vector.get(1).copied() == first.map(f32::from)
        });
    own.then_some(id)
}

#[test]
fn two_calls_in_flight_are_answered_out_of_order_and_each_caller_gets_its_own_vectors() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        let mut asked = Vec::new();
        for _ in 0..2 {
            let Some(Message::Encode { call, rows }) = talk.hear()? else { return Err("an encode".to_owned()) };
            asked.push((call.id, rows));
        }
        for (id, rows) in asked.iter().rev() {
            talk.say(&Message::Vectors { id: *id, width: 3, values: marked(*id, rows)? })?;
        }
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    let (few, many) = (vec![vec![10, 1]], vec![vec![20, 1], vec![21, 1]]);
    let (found_few, found_many) = std::thread::scope(|scope| {
        let first = scope.spawn(|| worker.encode(few.clone(), Urgency::Bulk));
        let second = scope.spawn(|| worker.encode(many.clone(), Urgency::Within(Duration::from_secs(20))));
        (first.join(), second.join())
    });
    let found_few = found_few.map_err(|_| "a caller panicked")??;
    let found_many = found_many.map_err(|_| "a caller panicked")??;
    let ids = [marks_of(&found_few, &few), marks_of(&found_many, &many)];
    let [Some(one), Some(other)] = ids else { return Err(format!("a caller got another's vectors: {ids:?}").into()) };
    assert_ne!(one.to_bits(), other.to_bits());
    drop(worker);
    let seen = finished(server)?;
    let sent: Vec<u64> = seen
        .iter()
        .filter_map(|message| match message {
            Message::Encode { call, .. } => Some(call.id),
            _ => None,
        })
        .collect();
    assert_eq!(sent.len(), 2);
    assert!(sent.iter().all(|id| *id == 1 || *id == 2));
    Ok(())
}

#[test]
fn an_answer_to_a_call_that_was_not_asked_breaks_the_link_and_every_later_call_says_why() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        talk.hear()?;
        talk.say(&Message::Vectors { id: 999, width: 3, values: vec![1.0; 3] })?;
        Ok(talk.seen)
    })?;
    let worker = joined(&address, &package)?;
    assert_eq!(worker.broken(), None);
    assert_eq!(worker.encode(vec![vec![1, 2]], Urgency::Bulk).err().as_deref(), Some(UNASKED));
    assert_eq!(worker.broken().as_deref(), Some(UNASKED));
    assert_eq!(
        worker.encode(vec![vec![1, 2]], Urgency::Within(Duration::from_secs(20))).err().as_deref(),
        Some(UNASKED)
    );
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn a_failure_without_a_call_id_breaks_the_link_with_its_reason() -> Tested {
    let (_folder, package) = opened(None)?;
    let reason = "only encode and rank are answered";
    let (address, server) = greeting_then(ready(&package), move |mut talk| {
        talk.hear()?;
        talk.say(&Message::Failed { id: 0, reason: reason.to_owned() })?;
        Ok(talk.seen)
    })?;
    let worker = joined(&address, &package)?;
    assert_eq!(worker.encode(vec![vec![1, 2]], Urgency::Bulk).err().as_deref(), Some(reason));
    assert_eq!(worker.broken().as_deref(), Some(reason));
    assert_eq!(worker.encode(vec![vec![1, 2]], Urgency::Bulk).err().as_deref(), Some(reason));
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn a_call_not_answered_within_the_patience_ends_the_worker_and_says_so() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), Talk::drain)?;
    let worker = Worker::joined(&address, TOKEN, &package, Duration::from_millis(200))?;
    let message = worker.encode(vec![vec![1, 2]], Urgency::Bulk).err().ok_or("an error")?;
    assert_eq!(message, "the model worker did not answer within 200 ms: it is ended");
    assert_eq!(worker.broken().as_deref(), Some(message.as_str()));
    assert_eq!(worker.encode(vec![vec![1, 2]], Urgency::Bulk).err().as_deref(), Some(message.as_str()));
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn a_damaged_answer_breaks_the_link_and_says_what_was_wrong() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        talk.hear()?;
        io::Write::write_all(&mut talk.stream, &[0xff; 16]).map_err(|error| error.to_string())?;
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    let message = worker.encode(vec![vec![1, 2]], Urgency::Bulk).err().ok_or("an error")?;
    assert_eq!(message, "a message larger than 256 MiB was announced");
    assert_eq!(worker.broken().as_deref(), Some(message.as_str()));
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn a_peer_that_never_greets_back_is_given_up_within_the_patience() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = remote(|mut talk| {
        talk.hear()?;
        talk.drain()
    })?;
    let message = Worker::joined(&address, TOKEN, &package, Duration::from_millis(200)).err().ok_or("an error")?;
    assert_eq!(message, "the model worker did not answer within 200 ms: it is ended");
    finished(server)?;
    Ok(())
}

#[test]
fn a_worker_that_stops_reading_fails_the_call_within_the_patience_and_lets_go() -> Tested {
    let (_folder, package) = opened(None)?;
    let (release, released) = mpsc::channel::<()>();
    let (address, server) = greeting_then(ready(&package), move |talk| {
        // It reads nothing more and holds the link open until the test is done with it.
        released.recv_timeout(Duration::from_secs(20)).ok();
        Ok(talk.seen)
    })?;
    let worker = Worker::joined(&address, TOKEN, &package, Duration::from_millis(300))?;
    let wide = vec![vec![7_u32; 1 << 20]; 8];
    let message = worker.encode(wide, Urgency::Bulk).err().ok_or("an error")?;
    assert_eq!(message, "the model worker did not answer within 300 ms: it is ended");
    drop(worker);
    release.send(())?;
    finished(server)?;
    Ok(())
}

#[test]
fn a_request_from_the_worker_breaks_the_link_as_unasked() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        let Some(Message::Encode { call, rows }) = talk.hear()? else { return Err("an encode".to_owned()) };
        talk.say(&Message::Encode { call, rows })?;
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    assert_eq!(worker.encode(vec![vec![1, 2]], Urgency::Bulk).err().as_deref(), Some(UNASKED));
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn an_urgent_call_past_its_limit_is_given_up_and_the_worker_answers_on() -> Tested {
    let (_folder, package) = opened(None)?;
    let (late, answer_late) = mpsc::channel::<()>();
    let (address, server) = greeting_then(ready(&package), move |mut talk| {
        let Some(Message::Encode { call: first, .. }) = talk.hear()? else { return Err("an encode".to_owned()) };
        answer_late.recv_timeout(Duration::from_secs(20)).map_err(|error| error.to_string())?;
        talk.say(&Message::Vectors { id: first.id, width: 3, values: vec![9.0; 3] })?;
        let Some(Message::Encode { call: second, .. }) = talk.hear()? else { return Err("an encode".to_owned()) };
        talk.say(&Message::Vectors { id: second.id, width: 3, values: vec![1.0, 2.0, 3.0] })?;
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    let given_up = worker.encode(vec![vec![1, 2]], Urgency::Within(Duration::from_millis(100))).err();
    assert_eq!(given_up.as_deref(), Some("the model worker did not answer within 100 ms"));
    assert_eq!(worker.broken(), None);
    late.send(())?;
    assert_eq!(worker.encode(vec![vec![4]], Urgency::Bulk)?, [vec![1.0, 2.0, 3.0]]);
    assert_eq!(worker.broken(), None);
    drop(worker);
    finished(server)?;
    Ok(())
}
