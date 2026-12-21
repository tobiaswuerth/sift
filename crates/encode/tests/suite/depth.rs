use std::time::Duration;

use sift_encode::worker::Worker;
use sift_encode::{Encoder, Running, Urgency};
use sift_proto::message::{Message, Ticket};

use crate::{Talk, Tested, finished, greeting_then, joined, marked, opened, ready};

struct Shot {
    call: Ticket,
    rows: Vec<Vec<u32>>,
}

fn shot(talk: &mut Talk) -> Result<Shot, String> {
    let Some(Message::Encode { call, rows }) = talk.hear()? else {
        return Err("an encode".to_owned());
    };
    Ok(Shot { call, rows })
}

fn vectors(shot: &Shot) -> Result<Message, String> {
    let values = marked(shot.call.id, &shot.rows)?;
    Ok(Message::Vectors { id: shot.call.id, width: 3, values })
}

fn burst(mut talk: Talk, events: &std::sync::mpsc::Sender<u64>) -> Result<Vec<Message>, String> {
    let first = shot(&mut talk)?;
    events.send(1).map_err(|error| error.to_string())?;
    let second = shot(&mut talk)?;
    events.send(2).map_err(|error| error.to_string())?;
    let urgent = shot(&mut talk)?;
    if !urgent.call.urgent {
        return Err("a bulk call took the place of the urgent one".to_owned());
    }
    talk.stream.set_read_timeout(Some(Duration::from_millis(100))).map_err(|error| error.to_string())?;
    if talk.hear().is_ok() {
        return Err("a third batch reached the worker before an answer".to_owned());
    }
    talk.stream.set_read_timeout(Some(crate::RIG_DEADLINE)).map_err(|error| error.to_string())?;
    talk.say(&vectors(&first)?)?;
    let third = shot(&mut talk)?;
    for one in [&second, &urgent, &third] {
        talk.say(&vectors(one)?)?;
    }
    talk.drain()
}

fn call(
    listen: &std::sync::mpsc::Receiver<()>,
    worker: &Worker,
    rows: Vec<Vec<u32>>,
    urgency: Urgency,
) -> Result<Vec<Vec<f32>>, String> {
    listen.recv_timeout(crate::RIG_DEADLINE).map_err(|error| error.to_string())?;
    worker.encode(rows, urgency).map_err(|fault| fault.to_string())
}

#[test]
fn the_link_keeps_two_batches_at_the_worker_and_sends_an_urgent_call_at_once() -> Tested {
    let (_folder, package) = opened(None)?;
    let (events, heard) = std::sync::mpsc::channel::<u64>();
    let (address, server) = greeting_then(ready(&package), move |talk| burst(talk, &events))?;
    let worker = joined(&address, &package)?;
    let (start_one, listen_one) = std::sync::mpsc::channel::<()>();
    let (start_two, listen_two) = std::sync::mpsc::channel::<()>();
    let (start_urgent, listen_urgent) = std::sync::mpsc::channel::<()>();
    let (start_three, listen_three) = std::sync::mpsc::channel::<()>();
    let outcome: Tested = std::thread::scope(|scope| {
        let worker = &worker;
        let one = scope.spawn(move || call(&listen_one, worker, vec![vec![10]], Urgency::Bulk));
        let two = scope.spawn(move || call(&listen_two, worker, vec![vec![20]], Urgency::Bulk));
        let urgent =
            scope.spawn(move || call(&listen_urgent, worker, vec![vec![40]], Urgency::Within(Duration::from_secs(10))));
        let three = scope.spawn(move || call(&listen_three, worker, vec![vec![30]], Urgency::Bulk));
        start_one.send(()).map_err(|error| error.to_string())?;
        assert_eq!(heard.recv_timeout(crate::RIG_DEADLINE).map_err(|error| error.to_string())?, 1);
        start_two.send(()).map_err(|error| error.to_string())?;
        assert_eq!(heard.recv_timeout(crate::RIG_DEADLINE).map_err(|error| error.to_string())?, 2);
        start_three.send(()).map_err(|error| error.to_string())?;
        start_urgent.send(()).map_err(|error| error.to_string())?;
        for handle in [one, two, urgent, three] {
            let vectors = handle.join().map_err(|_panicked| "a caller panicked")??;
            assert_eq!(vectors.len(), 1);
            assert_eq!(vectors.first().map(Vec::len), Some(3));
        }
        Ok(())
    });
    outcome?;
    assert_eq!(worker.broken(), None);
    drop(worker);
    finished(server)?;
    Ok(())
}
