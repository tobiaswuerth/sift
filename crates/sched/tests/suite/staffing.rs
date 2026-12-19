use std::io::{Error, ErrorKind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::time::Deadline;
use sift_sched::pool::{Job, Lost, Pool, spawned};
use sift_testkit::clock::{Still, until};

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_lost_job_says_what_happened() {
    assert_eq!(Lost::Late.to_string(), "the deadline passed before the work was done");
    assert_eq!(Lost::Broke("x".to_owned()).to_string(), "the work broke off: x");
}

#[test]
fn a_pool_that_cannot_staff_itself_ends_the_threads_it_started() {
    let calls = AtomicUsize::new(0);
    let returned = Arc::new(AtomicUsize::new(0));
    let ended = Arc::clone(&returned);
    let failing = |name: String, work: sift_sched::pool::Task| {
        if calls.fetch_add(1, Ordering::SeqCst) == 2 {
            return Err(Error::new(ErrorKind::OutOfMemory, "no thread"));
        }
        let ended = Arc::clone(&ended);
        spawned(&name, move || {
            work();
            ended.fetch_add(1, Ordering::SeqCst);
        })
        .map(|_running| ())
    };
    let failed = Pool::staffed(4, Arc::new(Still::default()), &failing).err();
    assert_eq!(failed.map(|error| error.to_string()), Some("no thread".to_owned()));
    until(|| returned.load(Ordering::SeqCst) == 2);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}

#[test]
fn a_pool_staffed_by_hand_answers_urgent_jobs() -> Tested {
    let clock = Arc::new(Still::default());
    let started = Mutex::new(Vec::new());
    let staffing = |name: String, work: sift_sched::pool::Task| {
        started.lock().map_err(|_poisoned| Error::other("poisoned"))?.push(name.clone());
        spawned(&name, work).map(|_running| ())
    };
    let pool = Pool::staffed(2, Arc::<Still>::clone(&clock), &staffing)?;
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(20));
    let doubled = |number: u64| -> Job<u64> { Box::new(move || number * 2) };
    assert_eq!(
        pool.urgent(deadline, (0..10).map(doubled).collect()),
        (0..10_u64).map(|n| Ok(n * 2)).collect::<Vec<_>>()
    );
    let mut seen = started.lock().map_err(|_poisoned| Error::other("poisoned"))?.clone();
    seen.sort();
    assert_eq!(seen, ["sift-pool-0", "sift-pool-1"]);
    Ok(())
}
