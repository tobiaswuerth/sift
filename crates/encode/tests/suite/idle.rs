use std::sync::{Arc, mpsc};
use std::time::Duration;

use sift_encode::worker::RemoteWorker;
use sift_encode::{Encoder, Running, Urgency, WorkerPatience};
use sift_proto::message::Message;
use sift_sched::pool::{Task, detach};
use sift_testkit::clock::{Still, until};
use sift_testkit::latch::Latch;
use sift_testkit::vouched::trusted;

use crate::scripted::{answer, shot};
use crate::{PATIENCE, RIG_DEADLINE, TOKEN, Tested, finished, greeting_then, joined, opened, ready, said, within};

const A_LITTLE: Duration = Duration::from_secs(1);
const LONGER: Duration = Duration::from_millis(1250);
const A_LOOK: Duration = Duration::from_millis(50);
const UNASKED: &str = "the model worker answered a call it was not asked: use the same sift on both ends";
const ENDED: &str = "the model worker did not answer within 20 s: it is ended";

#[test]
fn a_remote_worker_nobody_calls_for_longer_than_its_patience_is_kept_and_answers_the_next_call() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        let asked = shot(&mut talk)?;
        answer(&mut talk, &asked)?;
        talk.drain()
    })?;
    let worker = RemoteWorker::new(&address, TOKEN).joined(&package, &trusted()?, &within(A_LITTLE))?;
    assert!(Latch::default().closed_after(LONGER));
    assert_eq!(worker.broken(), None);
    assert_eq!(worker.encode(vec![vec![1, 2]], Urgency::Bulk)?.len(), 1);
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn a_worker_given_up_for_its_silence_is_told_as_that_also_once_its_link_has_ended() -> Tested {
    let (_folder, package) = opened(None)?;
    let (hear, heard) = mpsc::channel();
    let (address, server) = greeting_then(ready(&package), move |mut talk| {
        shot(&mut talk)?;
        hear.send(()).map_err(|error| error.to_string())?;
        talk.drain()
    })?;
    let clock = Arc::new(Still::default());
    let patience = WorkerPatience { clock: Arc::<Still>::clone(&clock), most: PATIENCE };
    let (leave, left) = mpsc::channel();
    let spawn = |name: String, work: Task| {
        let leave = leave.clone();
        let whole = move || {
            work();
            leave.send(()).unwrap_or_default();
        };
        detach(name, Box::new(whole))
    };
    let worker = RemoteWorker::new(&address, TOKEN).joined_with(&package, &trusted()?, &patience, &spawn)?;
    let batch = worker.submit(vec![vec![7]], Urgency::Bulk)?;
    heard.recv_timeout(RIG_DEADLINE)?;
    clock.advance(PATIENCE);
    assert!(batch.arrived(A_LOOK));
    assert_eq!(said(batch.finish()).as_deref(), Some(ENDED));
    assert_eq!([left.recv_timeout(RIG_DEADLINE), left.recv_timeout(RIG_DEADLINE)], [Ok(()); 2]);
    assert_eq!(worker.broken().map(|fault| fault.to_string()).as_deref(), Some(ENDED));
    finished(server)?;
    Ok(())
}

#[test]
fn a_second_answer_to_the_greeting_ends_the_link_as_one_that_nobody_asked() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        talk.say(&Message::Vectors { id: 0, width: 1, values: vec![1.0] })?;
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    finished(server)?;
    assert_eq!(worker.broken().map(|fault| fault.to_string()).as_deref(), Some(UNASKED));
    Ok(())
}

#[test]
fn a_second_answer_to_a_call_ends_the_link_and_the_first_is_the_one_that_counts() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        let id = shot(&mut talk)?.call.id;
        for value in [1.0, 2.0] {
            talk.say(&Message::Vectors { id, width: 1, values: vec![value] })?;
        }
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    let asked = worker.submit(vec![vec![7]], Urgency::Bulk)?;
    until(|| worker.broken().is_some());
    assert_eq!(worker.broken().map(|fault| fault.to_string()).as_deref(), Some(UNASKED));
    assert_eq!(asked.finish(), Ok(vec![vec![1.0]]));
    finished(server)?;
    Ok(())
}
