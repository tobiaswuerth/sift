use std::net::{Shutdown, TcpStream};
use std::sync::mpsc;

use sift_encode::worker::{RemoteWorker, Worker};
use sift_encode::{Encoder, Running, Urgency};
use sift_testkit::worker::Serving;

use crate::scripted::{answer, shot};
use crate::written::{Recorder, Written};
use crate::{PATIENCE, RIG_DEADLINE, TOKEN, Tested, finished, greeting_then, joined, marked, opened, patient, ready};

const DROPS: u32 = 1_000;
const ROUNDS: u64 = 100;

#[test]
fn a_call_dropped_a_thousand_times_before_it_was_sent_is_never_sent_and_leaves_the_link_open() -> Tested {
    let (_folder, package) = opened(None)?;
    let served = Serving::start(package.name(), TOKEN, "m")?;
    let stream = TcpStream::connect(&served.address)?;
    let (control, reading) = (stream.try_clone()?, stream.try_clone()?);
    let written = Written::holding(2);
    let to = Box::new(Recorder::new(stream, &written));
    let worker = Worker::paired(to, Box::new(reading), &package, TOKEN, &patient())?;
    let kept = worker.submit(vec![vec![1, 2]], Urgency::Bulk)?;
    assert!(written.held());
    for round in 0..DROPS {
        let urgency = if round % 2 == 0 { Urgency::Bulk } else { Urgency::Within(PATIENCE) };
        drop(worker.submit(vec![vec![3]], urgency)?);
    }
    written.release();
    assert_eq!(kept.finish()?.len(), 1);
    assert_eq!(worker.encode(vec![vec![4]], Urgency::Bulk)?.len(), 1);
    assert_eq!(served.asked(), [1, u64::from(DROPS) + 2]);
    assert_eq!(worker.broken(), None);
    control.shutdown(Shutdown::Both)?;
    drop(worker);
    Ok(())
}

#[test]
fn a_dropped_call_that_was_sent_has_its_late_answer_discarded_and_the_next_call_gets_its_own() -> Tested {
    let (_folder, package) = opened(None)?;
    let (heard, listen) = mpsc::channel::<()>();
    let (address, server) = greeting_then(ready(&package), move |mut talk| {
        for _ in 0..ROUNDS {
            let dropped = shot(&mut talk)?;
            heard.send(()).map_err(|error| error.to_string())?;
            let next = shot(&mut talk)?;
            answer(&mut talk, &dropped)?;
            answer(&mut talk, &next)?;
        }
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    for round in 0..ROUNDS {
        let pending = worker.submit(vec![vec![7]], Urgency::Bulk)?;
        listen.recv_timeout(RIG_DEADLINE)?;
        drop(pending);
        let rows = vec![vec![8]];
        let vectors = worker.encode(rows.clone(), Urgency::Bulk)?;
        assert_eq!(vectors.concat(), marked(round.saturating_mul(2).saturating_add(2), &rows)?);
    }
    assert_eq!(worker.broken(), None);
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn a_dropped_call_whose_answer_had_come_is_forgotten_and_the_link_stays_open() -> Tested {
    let (_folder, package) = opened(None)?;
    let served = Serving::start(package.name(), TOKEN, "m")?;
    let worker = RemoteWorker::new(&served.address, TOKEN).joined(&package, &patient())?;
    for _ in 0..ROUNDS {
        let answered_first = worker.submit(vec![vec![5]], Urgency::Bulk)?;
        assert_eq!(worker.encode(vec![vec![6]], Urgency::Bulk)?.len(), 1);
        drop(answered_first);
    }
    assert_eq!(served.asked().len(), usize::try_from(ROUNDS * 2)?);
    assert_eq!(worker.broken(), None);
    drop(worker);
    Ok(())
}
