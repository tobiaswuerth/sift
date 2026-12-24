use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::help::Helpers;
use sift_core::time::{Clock, Deadline};
use sift_sched::chain::{By, Chain, Spec, Step};
use sift_sched::pool::{Job, Naps, Pool, Task, Unended, spawned};
use sift_testkit::clock::{Counting, Still, until};
use sift_testkit::latch::Latch;

type Tested = Result<(), Box<dyn std::error::Error>>;

const LONG: Naps = Naps { idle: Duration::from_secs(30), patience: Duration::from_secs(30) };
const READS_INTO_A_REST: u64 = 2;
const READS_INTO_A_NAP: u64 = 2;
const READS_AFTER_A_RUN: u64 = 4;
const LOOKS: u64 = 10;

fn napping(clock: &Arc<Counting>) -> std::io::Result<Pool> {
    Pool::paced(1, Arc::<Counting>::clone(clock), LONG, &|name, work| spawned(&name, work).map(|_running| ()))
}

fn collecting(pool: &Pool, sink: &Arc<Mutex<Vec<u64>>>) -> Arc<Chain<u64>> {
    let sink = Arc::clone(sink);
    pool.chain(vec![Spec {
        name: "collect",
        room: 100,
        by: By::Pool(Box::new(move |item, _| locked(&sink).push(item))),
    }])
}

fn holding(pool: &Pool, entered: &Arc<AtomicBool>, released: &Arc<AtomicBool>) -> Arc<Chain<u64>> {
    let (entered, released) = (Arc::clone(entered), Arc::clone(released));
    pool.chain(vec![Spec {
        name: "hold",
        room: 100,
        by: By::Pool(Box::new(move |_item, _| {
            entered.store(true, Ordering::SeqCst);
            until(|| released.load(Ordering::SeqCst));
        })),
    }])
}

#[test]
fn a_napping_pool_thread_is_woken_by_new_work_and_by_the_end_of_the_pool() -> Tested {
    let sink = Arc::new(Mutex::new(Vec::new()));
    let ended = Arc::new(AtomicUsize::new(0));
    let finished = Arc::clone(&ended);
    let staffing = |name: String, work: Task| {
        let finished = Arc::clone(&finished);
        spawned(&name, move || {
            work();
            finished.fetch_add(1, Ordering::SeqCst);
        })
        .map(|_running| ())
    };
    let clock = Arc::new(Counting::default());
    let pool = Pool::paced(1, Arc::<Counting>::clone(&clock), LONG, &staffing)?;
    until(|| clock.reads() >= READS_INTO_A_REST);
    let chain = collecting(&pool, &sink);
    chain.feed(0, 5, 1);
    until(|| locked(&sink).len() == 1);
    assert_eq!(locked(&sink).clone(), [5]);
    pool.close()?;
    until(|| ended.load(Ordering::SeqCst) == 1);
    assert_eq!(ended.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn an_idle_pool_thread_waits_for_a_wake_and_reads_the_clock_no_more() -> Tested {
    let clock = Arc::new(Counting::default());
    let pool = napping(&clock)?;
    until(|| clock.reads() >= READS_INTO_A_REST);
    let looks = AtomicU64::new(0);
    until(|| looks.fetch_add(1, Ordering::SeqCst) >= LOOKS);
    assert_eq!(clock.reads(), READS_INTO_A_REST);
    pool.close()?;
    Ok(())
}

#[test]
fn a_pool_thread_with_nothing_urgent_to_run_naps_on_the_clock_while_an_urgent_call_lives() -> Tested {
    let clock = Arc::new(Counting::default());
    let pool = napping(&clock)?;
    let (stepping, stepped) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let chain = holding(&pool, &stepping, &stepped);
    chain.feed(0, 1, 1);
    until(|| stepping.load(Ordering::SeqCst));
    let (running, finish) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (began, ended) = (Arc::clone(&running), Arc::clone(&finish));
    let job: Job<u64> = Box::new(move || {
        began.store(true, Ordering::SeqCst);
        until(|| ended.load(Ordering::SeqCst));
        7
    });
    let watched = Arc::clone(&clock);
    let controller = std::thread::spawn(move || {
        until(|| running.load(Ordering::SeqCst));
        let before = watched.reads();
        stepped.store(true, Ordering::SeqCst);
        until(|| watched.reads() >= before + READS_AFTER_A_RUN);
        let napped = watched.reads() - before;
        finish.store(true, Ordering::SeqCst);
        napped
    });
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    assert_eq!(pool.urgent(deadline, vec![job]), [Ok(7)]);
    assert_eq!(controller.join().ok(), Some(READS_AFTER_A_RUN));
    pool.close()?;
    Ok(())
}

#[test]
fn a_napping_pool_thread_holds_no_chain_that_was_released() -> Tested {
    let total = Arc::new(AtomicU64::new(0));
    let watch = Arc::downgrade(&total);
    let clock = Arc::new(Counting::default());
    let (reads, counted) = (Arc::new(AtomicU64::new(0)), Arc::clone(&clock));
    let ran = Arc::clone(&reads);
    let pool = napping(&clock)?;
    let chain = pool.chain(vec![Spec {
        name: "count",
        room: 100,
        by: By::Pool(Box::new(move |item, _| {
            ran.store(counted.reads(), Ordering::SeqCst);
            total.fetch_add(item, Ordering::SeqCst);
        })),
    }]);
    chain.feed(0, 5, 1);
    until(|| watch.upgrade().is_some_and(|sum| sum.load(Ordering::SeqCst) == 5));
    until(|| clock.reads() >= reads.load(Ordering::SeqCst) + READS_AFTER_A_RUN);
    pool.release(&chain)?;
    drop(chain);
    until(|| watch.upgrade().is_none());
    assert_eq!(watch.strong_count(), 0);
    pool.close()?;
    Ok(())
}

#[test]
fn a_resting_pool_thread_looks_again_when_a_chain_is_let_go() -> Tested {
    let clock = Arc::new(Counting::default());
    let pool = napping(&clock)?;
    until(|| clock.reads() >= READS_INTO_A_REST);
    let gone = collecting(&pool, &Arc::default());
    let before = clock.reads();
    pool.dismiss(&gone);
    until(|| clock.reads() >= before + READS_INTO_A_REST);
    assert_eq!(clock.reads(), before + READS_INTO_A_REST);
    pool.close()?;
    Ok(())
}

#[test]
fn a_release_and_a_close_are_woken_by_the_end_of_the_work_they_wait_for() -> Tested {
    let clock = Arc::new(Counting::default());
    for closing in [false, true] {
        let pool = Arc::new(napping(&clock)?);
        let (entered, released) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let chain = holding(&pool, &entered, &released);
        chain.feed(0, 1, 1);
        until(|| entered.load(Ordering::SeqCst));
        let (asking, lined, holders) = (Arc::clone(&pool), Arc::clone(&chain), Arc::strong_count(&chain));
        let waiting = spawned("sift-test-waiter", move || {
            let ended = if closing { asking.close().is_ok() } else { asking.release(&lined).is_ok() };
            assert!(ended, "closing: {closing}");
        })?;
        until(|| closing || Arc::strong_count(&chain) < holders);
        Latch::default().closed_after(Duration::from_millis(20));
        released.store(true, Ordering::SeqCst);
        assert_eq!(waiting.join().ok(), Some(()), "closing: {closing}");
    }
    Ok(())
}

#[test]
fn the_jobs_of_a_request_wake_a_resting_thread_and_the_end_of_one_wakes_its_caller() -> Tested {
    let clock = Arc::new(Counting::default());
    let pool = napping(&clock)?;
    let caller = std::thread::current().id();
    let (theirs, ours) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let job = || -> Job<bool> {
        let (theirs, ours) = (Arc::clone(&theirs), Arc::clone(&ours));
        Box::new(move || {
            let mine = std::thread::current().id() == caller;
            if mine {
                until(|| theirs.load(Ordering::SeqCst));
                ours.store(true, Ordering::SeqCst);
            } else {
                theirs.store(true, Ordering::SeqCst);
                until(|| ours.load(Ordering::SeqCst));
                Latch::default().closed_after(Duration::from_millis(20));
            }
            mine
        })
    };
    until(|| clock.reads() >= READS_INTO_A_REST);
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
    let mut answers = pool.urgent(deadline, vec![job(), job()]);
    answers.sort_by_key(|answer| *answer == Ok(true));
    assert_eq!(answers, [Ok(false), Ok(true)]);
    pool.close()?;
    Ok(())
}

#[test]
fn the_end_of_a_request_wakes_a_thread_for_the_work_that_waited() -> Tested {
    let clock = Arc::new(Counting::default());
    let pool = napping(&clock)?;
    let sink = Arc::new(Mutex::new(Vec::new()));
    until(|| clock.reads() >= READS_INTO_A_REST);
    let chain = collecting(&pool, &sink);
    let caller = std::thread::current().id();
    let (theirs, over) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let job = || -> Job<Vec<u64>> {
        let (chain, clock, sink) = (Arc::clone(&chain), Arc::clone(&clock), Arc::clone(&sink));
        let (theirs, over) = (Arc::clone(&theirs), Arc::clone(&over));
        Box::new(move || {
            if std::thread::current().id() != caller {
                theirs.store(true, Ordering::SeqCst);
                until(|| over.load(Ordering::SeqCst));
                return Vec::new();
            }
            until(|| theirs.load(Ordering::SeqCst));
            chain.feed(0, 9, 1);
            let before = clock.reads();
            over.store(true, Ordering::SeqCst);
            until(|| clock.reads() >= before + READS_INTO_A_NAP);
            Latch::default().closed_after(Duration::from_millis(20));
            locked(&sink).clone()
        })
    };
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
    assert_eq!(pool.urgent(deadline, vec![job(), job()]), [Ok(Vec::new()), Ok(Vec::new())]);
    until(|| !locked(&sink).is_empty());
    assert_eq!(*locked(&sink), [9]);
    pool.close()?;
    Ok(())
}

struct Breaking;

impl Drop for Breaking {
    fn drop(&mut self) {
        std::panic::resume_unwind(Box::new("what a job held broke as it was dropped"));
    }
}

#[test]
fn a_request_that_unwinds_lets_the_other_work_go_on() -> Tested {
    let clock = Arc::new(Still::default());
    let pool = Pool::start(0, Arc::<Still>::clone(&clock))?;
    let (leaping, held) = (Arc::clone(&clock), Breaking);
    let first: Job<()> = Box::new(move || leaping.advance(Duration::from_secs(60)));
    let second: Job<()> = Box::new(move || drop(held));
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    let asked = catch_unwind(AssertUnwindSafe(|| pool.urgent(deadline, vec![first, second])));
    let broke = asked.err().and_then(|why| why.downcast_ref::<&str>().copied());
    assert_eq!(broke, Some("what a job held broke as it was dropped"));
    let chain = pool.chain(vec![Spec { name: "leased", room: 1, by: By::Lease }]);
    chain.feed(0, 3, 1);
    let lease = chain.lease(0, Duration::from_millis(1), &|_, _| true).ok_or("a lease")?;
    assert_eq!(lease.units().first().map(|unit| unit.item), Some(3));
    pool.close()?;
    Ok(())
}

struct Asking {
    helpers: Arc<dyn Helpers>,
    told: Arc<Mutex<Vec<usize>>>,
}

impl Drop for Asking {
    fn drop(&mut self) {
        locked(&self.told).push(self.helpers.hands());
    }
}

#[test]
fn what_a_chain_held_may_ask_the_pool_as_the_pool_closes() -> Tested {
    let pool = Pool::start(0, Arc::new(Still::default()))?;
    let told = Arc::new(Mutex::new(Vec::new()));
    let asking = Asking { helpers: pool.spare(), told: Arc::clone(&told) };
    let step: Step<u64> = Box::new(move |_, _| locked(&asking.told).clear());
    drop(pool.chain(vec![Spec { name: "asking", room: 1, by: By::Pool(step) }]));
    pool.close()?;
    assert_eq!(*locked(&told), [1]);
    Ok(())
}

#[test]
fn a_chain_let_go_while_a_thread_still_steps_it_makes_the_resting_ones_look_again() -> Tested {
    let clock = Arc::new(Counting::default());
    let shared: Arc<dyn Clock> = Arc::<Counting>::clone(&clock);
    let pool = Pool::paced(2, shared, LONG, &|name, work| spawned(&name, work).map(drop))?;
    until(|| clock.reads() >= READS_INTO_A_REST * 2);
    let (entered, released) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let chain = holding(&pool, &entered, &released);
    chain.feed(0, 1, 1);
    until(|| entered.load(Ordering::SeqCst));
    Latch::default().closed_after(Duration::from_millis(20));
    let before = clock.reads();
    pool.dismiss(&chain);
    until(|| clock.reads() >= before + READS_INTO_A_REST);
    assert!(!released.swap(true, Ordering::SeqCst), "the step still runs as the other thread looks again");
    pool.close()?;
    Ok(())
}

struct Releasing {
    pool: Weak<Pool>,
    other: Arc<OnceLock<Arc<Chain<u64>>>>,
    told: Arc<Mutex<Vec<Result<(), Unended>>>>,
}

impl Drop for Releasing {
    fn drop(&mut self) {
        let released = self.pool.upgrade().zip(self.other.get()).map(|(pool, other)| pool.release(other));
        locked(&self.told).extend(released);
    }
}

#[test]
fn what_a_chain_held_may_release_another_chain_as_the_pool_closes() -> Tested {
    let naps = Naps { idle: Duration::from_millis(1), patience: Duration::from_millis(50) };
    let pool = Arc::new(Pool::paced(0, Arc::new(Still::default()), naps, &|_, _| Ok(()))?);
    let (told, other) = (Arc::new(Mutex::new(Vec::new())), Arc::new(OnceLock::new()));
    let held = Releasing { pool: Arc::downgrade(&pool), other: Arc::clone(&other), told: Arc::clone(&told) };
    let step: Step<u64> = Box::new(move |_, _| locked(&held.told).clear());
    drop(pool.chain(vec![Spec { name: "releasing", room: 1, by: By::Pool(step) }]));
    assert_eq!(other.set(collecting(&pool, &Arc::default())).ok(), Some(()));
    pool.close()?;
    assert_eq!(*locked(&told), [Ok(())]);
    Ok(())
}
