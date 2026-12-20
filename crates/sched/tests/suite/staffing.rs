use std::io::{Error, ErrorKind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::time::{Clock, Deadline, Moment};
use sift_sched::pool::{Alongside, Job, Lost, Naps, Pool, Stuck, alongside, spawned};
use sift_testkit::clock::{Still, Ticking, until};
use sift_testkit::latch::Latch;

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_thread_name_with_a_null_byte_is_refused() {
    let refused = spawned("sift\0pool", || {}).err().map(|error| error.kind());
    assert_eq!(refused, Some(ErrorKind::InvalidInput));
}

#[test]
fn work_alongside_with_no_jobs_runs_only_the_caller() {
    let jobs: Vec<Box<dyn FnOnce() -> u8 + Send>> = Vec::new();
    let Alongside { jobs: done, main: kept } = alongside(jobs, || 7);
    assert_eq!((done, kept), (Vec::new(), 7));
}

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
    pool.close()?;
    Ok(())
}

#[test]
fn the_pool_naps_and_waits_as_long_as_it_always_did_unless_told_otherwise() {
    let naps = Naps::default();
    assert_eq!(naps.idle, Duration::from_millis(50));
    assert_eq!(naps.patience, Duration::from_secs(5));
}

#[test]
fn a_pool_gives_up_on_a_thread_that_never_ends_after_its_patience_on_the_clock() -> Tested {
    let clock = Arc::new(Ticking::default());
    clock.tick(Duration::from_millis(1));
    let blocked = Arc::new(Latch::default());
    let naps = Naps { idle: Duration::from_millis(1), patience: Duration::from_millis(5) };
    let release = Arc::clone(&blocked);
    let stuck = move |name: String, work: sift_sched::pool::Task| {
        let waiting = Arc::clone(&release);
        spawned(&name, move || {
            waiting.closed_after(Duration::from_secs(20));
            work();
        })
        .map(|_running| ())
    };
    let pool = Pool::paced(1, Arc::<Ticking>::clone(&clock), naps, &stuck)?;
    let left = pool.close();
    blocked.release();
    assert_eq!(left, Err(Stuck { names: vec!["sift-pool-0".to_owned()] }));
    assert_eq!(clock.now(), Moment::at(6_000_000));
    Ok(())
}
