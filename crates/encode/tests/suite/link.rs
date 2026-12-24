use std::io;
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sift_encode::worker::{RemoteWorker, Worker};
use sift_encode::{Encoder, Running, Urgency, WorkerFault};
use sift_proto::inside::ReadTerms;
use sift_proto::message::{Message, Sent, Ticket};
use sift_proto::readout::Readout;
use sift_reach::dial::Dialer;
use sift_reach::network::Network;
use sift_sched::pool::{Task, spawned};
use sift_testkit::clock::Still;
use sift_testkit::latch::Latch;
use sift_testkit::vouched::{self, trusted};
use sift_testkit::worker::Serving;

use crate::written::{Cut, Recorder, Written};
use crate::{
    RIG_DEADLINE, TOKEN, Talk, Tested, finished, greeting_then, joined, marked, opened, patient, ready, remote, said,
    within,
};

const UNASKED: &str = "the model worker answered a call it was not asked: use the same sift on both ends";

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
    let worker =
        RemoteWorker::new(&address, TOKEN).joined(&package, &trusted()?, &within(Duration::from_millis(200)))?;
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
    let message = RemoteWorker::new(&address, TOKEN)
        .joined(&package, &trusted()?, &within(Duration::from_millis(200)))
        .err()
        .ok_or("an error")?
        .to_string();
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
fn a_failure_that_comes_after_its_caller_gave_up_ends_the_worker() -> Tested {
    let (_folder, package) = opened(None)?;
    let (late, answer_late) = std::sync::mpsc::channel::<()>();
    let (heard, listen) = std::sync::mpsc::channel::<()>();
    let (address, server) = greeting_then(ready(&package), move |mut talk| {
        let Some(Message::Encode { call: first, .. }) = talk.hear()? else { return Err("an encode".to_owned()) };
        heard.send(()).map_err(|error| error.to_string())?;
        answer_late.recv_timeout(Duration::from_secs(20)).map_err(|error| error.to_string())?;
        let Some(Message::Encode { .. }) = talk.hear()? else { return Err("a second encode".to_owned()) };
        talk.say(&Message::Failed { id: first.id, reason: "out of memory".to_owned() })?;
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    let pending = worker.submit(vec![vec![1, 2]], Urgency::Within(Duration::from_millis(100)))?;
    listen.recv_timeout(crate::PATIENCE)?;
    assert_eq!(said(pending.finish()).as_deref(), Some("the model worker did not answer within 100 ms"));
    assert_eq!(worker.broken(), None);
    let waiting = worker.submit(vec![vec![4]], Urgency::Bulk)?;
    late.send(())?;
    assert_eq!(waiting.finish(), Err(WorkerFault::Ended("out of memory".to_owned())));
    assert_eq!(worker.broken(), Some(WorkerFault::Ended("out of memory".to_owned())));
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn an_urgent_call_past_its_limit_is_given_up_and_the_worker_answers_on() -> Tested {
    let (_folder, package) = opened(None)?;
    let (late, answer_late) = std::sync::mpsc::channel::<()>();
    let (heard, listen) = std::sync::mpsc::channel::<()>();
    let (address, server) = greeting_then(ready(&package), move |mut talk| {
        let Some(Message::Encode { call: first, .. }) = talk.hear()? else { return Err("an encode".to_owned()) };
        heard.send(()).map_err(|error| error.to_string())?;
        answer_late.recv_timeout(Duration::from_secs(20)).map_err(|error| error.to_string())?;
        talk.say(&Message::Vectors { id: first.id, width: 3, values: vec![9.0; 3] })?;
        let Some(Message::Encode { call: second, .. }) = talk.hear()? else { return Err("an encode".to_owned()) };
        talk.say(&Message::Vectors { id: second.id, width: 3, values: vec![1.0, 2.0, 3.0] })?;
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    let pending = worker.submit(vec![vec![1, 2]], Urgency::Within(Duration::from_millis(100)))?;
    listen.recv_timeout(crate::PATIENCE)?;
    let given_up = said(pending.finish());
    assert_eq!(given_up.as_deref(), Some("the model worker did not answer within 100 ms"));
    assert_eq!(worker.broken(), None);
    late.send(())?;
    assert_eq!(worker.encode(vec![vec![4]], Urgency::Bulk)?, [vec![1.0, 2.0, 3.0]]);
    assert_eq!(worker.broken(), None);
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn a_failed_send_fails_a_waiting_call_at_once_with_its_cause() -> Tested {
    let (_folder, package) = opened(None)?;
    let served = Serving::start(package.name(), TOKEN, "m")?;
    let stream = vouched::joined(&served.address)?;
    let control = stream.clone();
    let reading = stream.clone();
    let to = Box::new(Cut::after_greeting(stream, io::ErrorKind::Other, "the line broke")?);
    let worker = Worker::paired(to, Box::new(reading), &package, TOKEN, &patient())?;
    let message = said(worker.encode(vec![vec![1, 2]], Urgency::Bulk)).ok_or("an error")?;
    assert_eq!(message, "the model worker could not be told: the line broke");
    assert_eq!(worker.broken().map(|fault| fault.to_string()).as_deref(), Some(message.as_str()));
    control.cut();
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
    let failed = RemoteWorker::new(&served.address, TOKEN)
        .joined_with(&package, &trusted()?, &patient(), &spawn)
        .err()
        .ok_or("an error")?
        .to_string();
    assert_eq!(failed, "no thread could be started: the test refused the reader thread");
    assert!(!finished_writer.closed_after(RIG_DEADLINE));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let refused =
        |_name: String, _work: Task| -> io::Result<()> { Err(io::Error::other("the test refused the writer thread")) };
    let first = RemoteWorker::new(&served.address, TOKEN)
        .joined_with(&package, &trusted()?, &patient(), &refused)
        .err()
        .ok_or("an error")?
        .to_string();
    assert_eq!(first, "no thread could be started: the test refused the writer thread");
    Ok(())
}

#[test]
fn a_clean_pair_drop_tells_the_worker_bye() -> Tested {
    let (_folder, package) = opened(None)?;
    let served = Serving::start(package.name(), TOKEN, "m")?;
    let stream = vouched::joined(&served.address)?;
    let reading = stream.clone();
    let worker = Worker::paired(Box::new(stream), Box::new(reading), &package, TOKEN, &patient())?;
    assert_eq!(worker.model().front, package.name());
    drop(worker);
    Ok(())
}

#[test]
fn a_blocks_answer_or_a_convert_request_breaks_the_link_for_the_model_worker() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        let Some(Message::Encode { call, .. }) = talk.hear()? else { return Err("an encode".to_owned()) };
        talk.say(&Message::Readouts { id: call.id, readouts: Readout::whole(Vec::new()) })?;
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
        talk.say(&Message::Convert {
            call,
            name: "note.log".to_owned(),
            sent: Sent::Bytes(Vec::new()),
            terms: ReadTerms::default(),
        })?;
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
    let stream = vouched::joined(&served.address)?;
    let control = stream.clone();
    let reading = stream.clone();
    let written = Written::holding(2);
    let to = Box::new(Recorder::new(stream, &written));
    let worker = Worker::paired(to, Box::new(reading), &package, TOKEN, &patient())?;
    let outcome: Tested = std::thread::scope(|scope| {
        let first = scope.spawn(|| worker.encode(vec![vec![1, 2]], Urgency::Bulk));
        assert!(written.held());
        let bulk = worker.submit(vec![vec![3]], Urgency::Bulk)?;
        let urgent = worker.submit(vec![vec![4]], Urgency::Within(crate::PATIENCE))?;
        written.release();
        let vectors = first.join().map_err(|_panicked| "a caller panicked")??;
        assert_eq!(vectors.len(), 1);
        assert_eq!(vectors.first().map(Vec::len), Some(128));
        assert_eq!((urgent.finish()?.len(), bulk.finish()?.len()), (1, 1));
        assert_eq!(served.asked(), [1, 3, 2]);
        Ok(())
    });
    outcome?;
    assert_eq!(worker.broken(), None);
    control.cut();
    drop(worker);
    Ok(())
}

#[derive(Default)]
struct Nameless {
    asked: AtomicUsize,
}

impl Network for Nameless {
    fn places(&self, _address: &str) -> io::Result<Vec<SocketAddr>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        Err(io::Error::other("the test knows no name"))
    }

    fn connect(&self, _place: &SocketAddr, _most: Duration) -> io::Result<TcpStream> {
        Err(io::Error::other("the test connects nowhere"))
    }
}

#[test]
fn every_start_of_a_remote_worker_looks_its_name_up_through_the_one_dialer_it_was_given() -> Tested {
    let (_folder, package) = opened(None)?;
    let network = Arc::new(Nameless::default());
    let dialer = Dialer::new(Arc::<Nameless>::clone(&network), Arc::new(Still::default()));
    let remote = RemoteWorker::through(dialer, "models.example.org:7420", TOKEN);
    for starts in 1..=2 {
        let failed = remote.joined(&package, &trusted()?, &patient()).err().ok_or("an error")?.to_string();
        assert!(failed.contains("the test knows no name"), "{failed}");
        assert_eq!(network.asked.load(Ordering::SeqCst), starts);
    }
    Ok(())
}
