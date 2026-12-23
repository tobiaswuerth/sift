use std::collections::HashSet;
use std::io;
use std::net::{Shutdown, TcpStream};
use std::process::ExitStatus;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::worker::Worker;
use sift_encode::{Attended, Encoder, Urgency, Wires, WorkerPatience};
use sift_testkit::clock::{Still, until};

use crate::scripted::shot;
use crate::{PATIENCE, Tested, finished, greeting_then, opened, ready, said};

const ENDED: &str = "the model worker did not answer within 20 s: it is ended";
const SOON: Urgency = Urgency::Within(Duration::from_millis(1));

#[derive(Default)]
struct Undying {
    kills: AtomicU64,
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
        Ok(None)
    }
}

#[test]
fn a_search_that_ends_a_stuck_worker_kills_it_and_does_not_wait_for_it_to_be_gone() -> Tested {
    let (_folder, package) = opened(None)?;
    let (address, server) = greeting_then(ready(&package), |mut talk| {
        shot(&mut talk)?;
        talk.drain()
    })?;
    let line = TcpStream::connect(&address)?;
    let wires = Wires { to: Box::new(line.try_clone()?), from: Box::new(line.try_clone()?) };
    let clock = Arc::new(Still::default());
    let patience = WorkerPatience { clock: Arc::<Still>::clone(&clock), most: PATIENCE };
    let seen = Arc::new(Undying::default());
    let worker = Worker::attended(wires, Box::new(Stubborn { seen: Arc::clone(&seen) }), &package, &patience)?;
    drop(worker.submit(vec![vec![7]], SOON)?.finish());
    clock.advance(PATIENCE);
    let searching = std::thread::current().id();
    for _ in 0..2 {
        assert_eq!(said(worker.encode(vec![vec![9]], SOON)).as_deref(), Some(ENDED));
        assert_ne!(seen.kills.load(Ordering::SeqCst), 0);
        assert!(!locked(&seen.waiting).contains(&searching), "the search waited for the worker's end");
    }
    drop(worker);
    assert!(!locked(&seen.waiting).contains(&searching), "the last holder waited for the worker's end");
    line.shutdown(Shutdown::Both)?;
    finished(server)?;
    until(|| !locked(&seen.waiting).is_empty());
    Ok(())
}
