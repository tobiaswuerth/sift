use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use sift_encode::worker::{RemoteWorker, Worker};
use sift_encode::{Encoder, Running, Urgency, WorkerFault};
use sift_model::package::Package;
use sift_proto::message::Message;
use sift_sched::pool::{Task, detach};
use sift_testkit::vouched::{self, trusted};

use crate::{RIG_DEADLINE, TOKEN, Talk, Tested, finished, greeting_then, joined, opened, patient, ready};

#[test]
fn dropping_a_paired_worker_says_bye_before_the_link_ends() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        while let Some(message) = talk.hear()? {
            if message == Message::Bye {
                break;
            }
        }
        Ok(talk.seen)
    })?;
    let stream = vouched::joined(&address)?;
    let reading = stream.clone();
    drop(Worker::paired(Box::new(stream), Box::new(reading), &package, TOKEN, &patient())?);
    assert_eq!(finished(server)?.last(), Some(&Message::Bye));
    Ok(())
}

#[test]
fn a_worker_that_is_retired_is_hung_up_on_at_once_and_answers_nobody_after_it() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), Talk::drain)?;
    let worker = joined(&address, &package)?;
    worker.retire("its vectors are none");
    finished(server)?;
    let ended = WorkerFault::Ended("its vectors are none".to_owned());
    assert_eq!(worker.broken(), Some(ended.clone()));
    assert_eq!(worker.encode(vec![vec![1, 2]], Urgency::Bulk), Err(ended));
    Ok(())
}

fn cycle(package: &Package) -> Result<(), String> {
    let (address, server) = greeting_then(ready(package), Talk::drain).map_err(|error| error.to_string())?;
    drop(joined(&address, package)?);
    finished(server).map_err(|error| error.to_string())?;
    Ok(())
}

fn rounds(package: &Package, completed: &AtomicUsize) -> Result<(), String> {
    for _ in 0..16 {
        cycle(package)?;
        completed.fetch_add(1, Ordering::SeqCst);
    }
    Ok(())
}

#[test]
fn dropping_a_joined_worker_hangs_the_link_up_at_once_for_every_connection() -> Tested {
    let (_folder, package) = opened(None)?;
    let completed = AtomicUsize::new(0);
    let outcomes: Vec<Result<(), String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..32).map(|_| scope.spawn(|| rounds(&package, &completed))).collect();
        handles
            .into_iter()
            .map(|handle| match handle.join() {
                Ok(outcome) => outcome,
                Err(_panicked) => Err("a caller panicked".to_owned()),
            })
            .collect()
    });
    for outcome in outcomes {
        outcome?;
    }
    assert_eq!(completed.load(Ordering::SeqCst), 512);
    Ok(())
}

#[test]
fn a_remote_worker_that_froze_and_holds_its_end_leaves_no_thread_behind_once_it_is_let_go() -> Tested {
    let (_folder, package) = opened(None)?;
    let ((hear, heard), (thaw, thawed)) = (mpsc::channel(), mpsc::channel::<()>());
    let (address, server) = greeting_then(ready(&package), move |mut talk| {
        talk.hear()?;
        hear.send(()).map_err(|error| error.to_string())?;
        thawed.recv_timeout(RIG_DEADLINE).map_err(|error| error.to_string())?;
        Ok(talk.seen)
    })?;
    let (leave, left) = mpsc::channel();
    let spawn = |name: String, work: Task| {
        let leave = leave.clone();
        let whole = move || {
            work();
            leave.send(()).unwrap_or_default();
        };
        detach(name, Box::new(whole))
    };
    let worker = RemoteWorker::new(&address, TOKEN).joined_with(&package, &trusted()?, &patient(), &spawn)?;
    let asked = worker.submit(vec![vec![1]], Urgency::Bulk)?;
    heard.recv_timeout(RIG_DEADLINE)?;
    drop((asked, worker));
    assert_eq!([left.recv_timeout(RIG_DEADLINE), left.recv_timeout(RIG_DEADLINE)], [Ok(()); 2]);
    thaw.send(())?;
    finished(server)?;
    Ok(())
}

#[test]
fn a_remote_worker_that_says_what_nobody_asked_is_hung_up_on_though_nobody_calls_it_again() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        talk.say(&Message::Vectors { id: 77, width: 1, values: vec![1.0] })?;
        talk.drain()
    })?;
    let worker = joined(&address, &package)?;
    finished(server)?;
    assert!(worker.broken().is_some_and(|fault| fault.to_string().contains("not asked")), "{:?}", worker.broken());
    Ok(())
}
