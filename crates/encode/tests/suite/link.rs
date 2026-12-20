use std::io::{self, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_encode::worker::Worker;
use sift_encode::{Encoder, Running, Urgency};
use sift_proto::message::{Message, Ticket};
use sift_sched::pool::{Task, spawned};
use sift_testkit::clock::until;
use sift_testkit::latch::Latch;
use sift_testkit::worker::Serving;

use crate::{TOKEN, Talk, Tested, finished, greeting_then, joined, opened, ready, remote, said};

const UNASKED: &str = "the model worker answered a call it was not asked: use the same sift on both ends";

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
    let found_few = found_few.map_err(|_panicked| "a caller panicked")??;
    let found_many = found_many.map_err(|_panicked| "a caller panicked")??;
    let ids = [marks_of(&found_few, &few), marks_of(&found_many, &many)];
    let [Some(one), Some(other)] = ids else { return Err(format!("a caller got another's vectors: {ids:?}").into()) };
    assert_ne!(one.to_bits(), other.to_bits());
    drop(worker);
    let seen = finished(server)?;
    let sent: Vec<u64> = seen
        .iter()
        .filter_map(|message| {
            let Message::Encode { call, .. } = message else { return None };
            Some(call.id)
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
    assert_eq!(said(worker.encode(vec![vec![1, 2]], Urgency::Bulk)).as_deref(), Some(UNASKED));
    assert_eq!(worker.broken().map(|fault| fault.to_string()).as_deref(), Some(UNASKED));
    assert_eq!(
        said(worker.encode(vec![vec![1, 2]], Urgency::Within(Duration::from_secs(20)))).as_deref(),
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
    assert_eq!(said(worker.encode(vec![vec![1, 2]], Urgency::Bulk)).as_deref(), Some(reason));
    assert_eq!(worker.broken().map(|fault| fault.to_string()).as_deref(), Some(reason));
    assert_eq!(said(worker.encode(vec![vec![1, 2]], Urgency::Bulk)).as_deref(), Some(reason));
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn a_call_not_answered_within_the_patience_ends_the_worker_and_says_so() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), Talk::drain)?;
    let worker = Worker::joined(&address, TOKEN, &package, Duration::from_millis(200))?;
    let message = said(worker.encode(vec![vec![1, 2]], Urgency::Bulk)).ok_or("an error")?;
    assert_eq!(message, "the model worker did not answer within 200 ms: it is ended");
    assert_eq!(worker.broken().map(|fault| fault.to_string()).as_deref(), Some(message.as_str()));
    assert_eq!(said(worker.encode(vec![vec![1, 2]], Urgency::Bulk)).as_deref(), Some(message.as_str()));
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
    let message = said(worker.encode(vec![vec![1, 2]], Urgency::Bulk)).ok_or("an error")?;
    assert_eq!(message, "a message larger than 256 MiB was announced");
    assert_eq!(worker.broken().map(|fault| fault.to_string()).as_deref(), Some(message.as_str()));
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
    let message =
        Worker::joined(&address, TOKEN, &package, Duration::from_millis(200)).err().ok_or("an error")?.to_string();
    assert_eq!(message, "the model worker did not answer within 200 ms: it is ended");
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
    assert_eq!(said(worker.encode(vec![vec![1, 2]], Urgency::Bulk)).as_deref(), Some(UNASKED));
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn an_urgent_call_past_its_limit_is_given_up_and_the_worker_answers_on() -> Tested {
    let (_folder, package) = opened(None)?;
    let (late, answer_late) = std::sync::mpsc::channel::<()>();
    let (address, server) = greeting_then(ready(&package), move |mut talk| {
        let Some(Message::Encode { call: first, .. }) = talk.hear()? else { return Err("an encode".to_owned()) };
        answer_late.recv_timeout(Duration::from_secs(20)).map_err(|error| error.to_string())?;
        talk.say(&Message::Vectors { id: first.id, width: 3, values: vec![9.0; 3] })?;
        let Some(Message::Encode { call: second, .. }) = talk.hear()? else { return Err("an encode".to_owned()) };
        talk.say(&Message::Vectors { id: second.id, width: 3, values: vec![1.0, 2.0, 3.0] })?;
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    let given_up = said(worker.encode(vec![vec![1, 2]], Urgency::Within(Duration::from_millis(100))));
    assert_eq!(given_up.as_deref(), Some("the model worker did not answer within 100 ms"));
    assert_eq!(worker.broken(), None);
    late.send(())?;
    assert_eq!(worker.encode(vec![vec![4]], Urgency::Bulk)?, [vec![1.0, 2.0, 3.0]]);
    assert_eq!(worker.broken(), None);
    drop(worker);
    finished(server)?;
    Ok(())
}

struct Breaking {
    inner: TcpStream,
    broken: bool,
}

impl Write for Breaking {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.broken {
            return Err(io::Error::other("the line broke"));
        }
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()?;
        self.broken = true;
        Ok(())
    }
}

#[test]
fn a_failed_send_fails_a_waiting_call_at_once_with_its_cause() -> Tested {
    let (_folder, package) = opened(None)?;
    let served = Serving::start(package.name(), TOKEN, "m")?;
    let stream = TcpStream::connect(&served.address)?;
    let control = stream.try_clone()?;
    let reading = stream.try_clone()?;
    let to = Box::new(Breaking { inner: stream, broken: false });
    let worker = Worker::paired(to, Box::new(reading), &package, TOKEN, Duration::from_millis(300))?;
    let message = said(worker.encode(vec![vec![1, 2]], Urgency::Bulk)).ok_or("an error")?;
    assert_eq!(message, "the model worker could not be told: the line broke");
    assert_eq!(worker.broken().map(|fault| fault.to_string()).as_deref(), Some(message.as_str()));
    control.shutdown(Shutdown::Both)?;
    drop(worker);
    Ok(())
}

#[test]
fn a_thread_that_cannot_start_ends_the_link_and_the_writer_leaves() -> Tested {
    let (_folder, package) = opened(None)?;
    let served = Serving::start(package.name(), TOKEN, "m")?;
    let calls = AtomicUsize::new(0);
    let finished_writer = Arc::new(Latch::default());
    let spawn = |name: String, work: Task| -> io::Result<()> {
        if calls.fetch_add(1, Ordering::SeqCst) == 1 {
            return Err(io::Error::other("the test refused the reader thread"));
        }
        let finished = Arc::clone(&finished_writer);
        let running = spawned(
            &name,
            Box::new(move || {
                work();
                finished.release();
            }),
        )?;
        drop(running);
        Ok(())
    };
    let failed = Worker::joined_with(&served.address, TOKEN, &package, crate::PATIENCE, &spawn)
        .err()
        .ok_or("an error")?
        .to_string();
    assert_eq!(failed, "no thread could be started: the test refused the reader thread");
    assert!(!finished_writer.closed_after(Duration::from_secs(1)));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let refused =
        |_name: String, _work: Task| -> io::Result<()> { Err(io::Error::other("the test refused the writer thread")) };
    let first = Worker::joined_with(&served.address, TOKEN, &package, crate::PATIENCE, &refused)
        .err()
        .ok_or("an error")?
        .to_string();
    assert_eq!(first, "no thread could be started: the test refused the writer thread");
    Ok(())
}

#[derive(Default)]
struct Stopping {
    flushes: usize,
    blocked: bool,
    open: bool,
}

#[derive(Default)]
struct StopGate {
    state: Mutex<Stopping>,
    changed: Condvar,
}

impl StopGate {
    fn hold(&self) -> io::Result<()> {
        let mut state = locked(&self.state);
        state.flushes = state.flushes.saturating_add(1);
        if state.flushes != 2 {
            return Ok(());
        }
        state.blocked = true;
        self.changed.notify_all();
        let state = awaited(&self.changed, state, crate::PATIENCE, |state| !state.open);
        if state.open { Ok(()) } else { Err(io::ErrorKind::TimedOut.into()) }
    }

    fn blocked(&self) -> bool {
        awaited(&self.changed, locked(&self.state), crate::PATIENCE, |state| !state.blocked).blocked
    }

    fn release(&self) {
        locked(&self.state).open = true;
        self.changed.notify_all();
    }
}

struct Blocking {
    inner: TcpStream,
    gate: Arc<StopGate>,
}

impl Write for Blocking {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()?;
        self.gate.hold()
    }
}

#[test]
fn a_clean_pair_drop_tells_the_worker_bye() -> Tested {
    let (_folder, package) = opened(None)?;
    let served = Serving::start(package.name(), TOKEN, "m")?;
    let stream = TcpStream::connect(&served.address)?;
    let reading = stream.try_clone()?;
    let worker = Worker::paired(Box::new(stream), Box::new(reading), &package, TOKEN, crate::PATIENCE)?;
    assert_eq!(worker.model().front, package.name());
    drop(worker);
    Ok(())
}

#[test]
fn a_blocks_answer_or_a_convert_request_breaks_the_link_for_the_model_worker() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        let Some(Message::Encode { call, .. }) = talk.hear()? else { return Err("an encode".to_owned()) };
        talk.say(&Message::Blocks { id: call.id, blocks: Vec::new() })?;
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    assert_eq!(
        said(worker.encode(vec![vec![1, 2]], Urgency::Bulk)).as_deref(),
        Some("the model worker answered something else than vectors")
    );
    drop(worker);
    finished(server)?;
    let (second_address, second_server) = greeting_then(ready(&package), |mut talk| {
        let Some(Message::Encode { call, .. }) = talk.hear()? else { return Err("an encode".to_owned()) };
        let call = Ticket { id: call.id, urgent: false, budget_ms: 0 };
        talk.say(&Message::Convert { call, name: "note.log".to_owned(), bytes: Vec::new() })?;
        talk.drain()
    })?;
    let second_worker = joined(&second_address, &package)?;
    assert_eq!(said(second_worker.encode(vec![vec![1, 2]], Urgency::Bulk)).as_deref(), Some(UNASKED));
    drop(second_worker);
    finished(second_server)?;
    Ok(())
}

#[test]
fn an_urgent_call_is_sent_before_a_bulk_call_queued_ahead_of_it() -> Tested {
    let (_folder, package) = opened(None)?;
    let served = Serving::start(package.name(), TOKEN, "m")?;
    let stream = TcpStream::connect(&served.address)?;
    let control = stream.try_clone()?;
    let reading = stream.try_clone()?;
    let gate = Arc::new(StopGate::default());
    let to = Box::new(Blocking { inner: stream, gate: Arc::clone(&gate) });
    let worker = Worker::paired(to, Box::new(reading), &package, TOKEN, crate::PATIENCE)?;
    let outcome: Tested = std::thread::scope(|scope| {
        let first = scope.spawn(|| worker.encode(vec![vec![1, 2]], Urgency::Bulk));
        assert!(gate.blocked());
        let accepted_bulk = said(worker.encode(vec![vec![3]], Urgency::Within(Duration::ZERO)));
        assert_eq!(accepted_bulk.as_deref(), Some("the model worker did not answer within 0 ms"));
        let accepted_urgent = said(worker.encode(vec![vec![4]], Urgency::Within(Duration::from_millis(1))));
        assert_eq!(accepted_urgent.as_deref(), Some("the model worker did not answer within 1 ms"));
        gate.release();
        let vectors = first.join().map_err(|_panicked| "a caller panicked")??;
        assert_eq!(vectors.len(), 1);
        assert_eq!(vectors.first().map(Vec::len), Some(128));
        until(|| served.asked().len() == 3);
        assert_eq!(served.asked(), [1, 3, 2]);
        Ok(())
    });
    outcome?;
    assert_eq!(worker.broken(), None);
    control.shutdown(Shutdown::Both)?;
    drop(worker);
    Ok(())
}
