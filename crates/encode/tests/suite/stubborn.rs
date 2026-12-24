use std::collections::HashSet;
use std::io;
use std::process::ExitStatus;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::ThreadId;
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::worker::Worker;
use sift_encode::{Attended, Encoder, Urgency, Wires, WorkerPatience};
use sift_proto::message::Message;
use sift_testkit::clock::{Still, until};
use sift_testkit::vouched;

use crate::scripted::shot;
use crate::{PATIENCE, RIG_DEADLINE, Tested, finished, greeting_then, opened, patient, ready, said};

const ENDED: &str = "the model worker did not answer within 20 s: it is ended";
const SOON: Urgency = Urgency::Within(Duration::from_millis(1));
const A_LOOK: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Undying {
    kills: AtomicU64,
    looks_after_a_kill: AtomicU64,
    waiting: Mutex<HashSet<ThreadId>>,
}

struct Stubborn {
    seen: Arc<Undying>,
}

impl Attended for Stubborn {
    fn kill(&mut self) -> io::Result<()> {
        self.seen.kills.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn ended(&mut self) -> io::Result<Option<ExitStatus>> {
        locked(&self.seen.waiting).insert(std::thread::current().id());
        if self.seen.kills.load(Ordering::SeqCst) > 0 {
            self.seen.looks_after_a_kill.fetch_add(1, Ordering::SeqCst);
        }
        Ok(None)
    }
}

#[test]
fn a_search_that_ends_a_stuck_worker_kills_it_and_does_not_wait_for_it_to_be_gone() -> Tested {
    let (_folder, package) = opened(None)?;
    let (hear, heard) = mpsc::channel();
    let (address, server) = greeting_then(ready(&package), move |mut talk| {
        shot(&mut talk)?;
        hear.send(()).map_err(|error| error.to_string())?;
        talk.drain()
    })?;
    let line = vouched::joined(&address)?;
    let wires = Wires { to: Box::new(line.clone()), from: Box::new(line.clone()) };
    let clock = Arc::new(Still::default());
    let patience = WorkerPatience { clock: Arc::<Still>::clone(&clock), most: PATIENCE };
    let seen = Arc::new(Undying::default());
    let worker = Worker::attended(wires, Box::new(Stubborn { seen: Arc::clone(&seen) }), &package, &patience)?;
    let asked = worker.submit(vec![vec![7]], SOON)?;
    heard.recv_timeout(RIG_DEADLINE)?;
    drop(asked.finish());
    clock.advance(PATIENCE);
    let searching = std::thread::current().id();
    for _ in 0..2 {
        assert_eq!(said(worker.encode(vec![vec![9]], SOON)).as_deref(), Some(ENDED));
        assert_ne!(seen.kills.load(Ordering::SeqCst), 0);
        assert!(!locked(&seen.waiting).contains(&searching), "the search waited for the worker's end");
    }
    drop(worker);
    assert!(!locked(&seen.waiting).contains(&searching), "the last holder waited for the worker's end");
    line.cut();
    finished(server)?;
    until(|| !locked(&seen.waiting).is_empty());
    Ok(())
}

#[test]
fn a_worker_that_says_what_nobody_asked_is_killed_and_seen_off_though_nobody_calls_it_again() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        talk.say(&Message::Vectors { id: 77, width: 1, values: vec![1.0] })?;
        talk.drain()
    })?;
    let line = vouched::joined(&address)?;
    let wires = Wires { to: Box::new(line.clone()), from: Box::new(line.clone()) };
    let seen = Arc::new(Undying::default());
    let worker = Worker::attended(wires, Box::new(Stubborn { seen: Arc::clone(&seen) }), &package, &patient())?;
    until(|| seen.looks_after_a_kill.load(Ordering::SeqCst) > 0);
    assert_eq!(seen.kills.load(Ordering::SeqCst), 1);
    line.cut();
    drop(worker);
    finished(server)?;
    Ok(())
}

#[test]
fn a_silent_worker_whose_last_holder_leaves_without_an_answer_is_killed() -> Tested {
    let (_folder, package) = opened(None)?;
    let (hear, heard) = mpsc::channel();
    let (address, server) = greeting_then(ready(&package), move |mut talk| {
        shot(&mut talk)?;
        hear.send(()).map_err(|error| error.to_string())?;
        talk.drain()
    })?;
    let line = vouched::joined(&address)?;
    let wires = Wires { to: Box::new(line.clone()), from: Box::new(line.clone()) };
    let clock = Arc::new(Still::default());
    let patience = WorkerPatience { clock: Arc::<Still>::clone(&clock), most: PATIENCE };
    let seen = Arc::new(Undying::default());
    let worker = Worker::attended(wires, Box::new(Stubborn { seen: Arc::clone(&seen) }), &package, &patience)?;
    let batch = worker.submit(vec![vec![7]], Urgency::Bulk)?;
    heard.recv_timeout(RIG_DEADLINE)?;
    clock.advance(PATIENCE);
    assert!(batch.arrived(A_LOOK));
    assert_eq!(seen.kills.load(Ordering::SeqCst), 0);
    drop((batch, worker));
    assert_ne!(seen.kills.load(Ordering::SeqCst), 0);
    line.cut();
    finished(server)?;
    Ok(())
}
