use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::Deadline;
use sift_sched::chain::{By, Chain, Spec};
use sift_sched::pool::{Job, Naps, Pool, Task, spawned};
use sift_testkit::clock::{Counting, until};

type Tested = Result<(), Box<dyn std::error::Error>>;

const LONG: Naps = Naps { idle: Duration::from_secs(30), patience: Duration::from_secs(30) };
const READS_INTO_A_REST: u64 = 2;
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
