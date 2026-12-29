use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::Clock;
use sift_sched::chain::{By, Chain, Spec, Step, Stop, dry};
use sift_sched::pool::{Job, Naps, Pool, Stuck, Task, Unended, spawned};
use sift_testkit::clock::{Still, until};
use sift_testkit::latch::Latch;

use crate::watching::{Watching, waiting};

type Tested = Result<(), Box<dyn std::error::Error>>;

const CLOSED: &str = "the pool closed before the work was done";
const LONG: Duration = Duration::from_secs(8);
const HOUR: Duration = Duration::from_secs(3_600);

struct Out {
    chain: Arc<Chain<u64>>,
    ending: Arc<Latch>,
}

impl Out {
    fn of(pool: &Pool) -> Self {
        let (begun, ending) = (Arc::new(Latch::default()), Arc::new(Latch::default()));
        let (beginning, held) = (Arc::clone(&begun), Arc::clone(&ending));
        let step: Step<u64> = Box::new(move |_, _| {
            beginning.release();
            held.closed_after(LONG);
        });
        let chain = pool.chain(vec![Spec { name: "out", room: 9, by: By::Pool(step) }]);
        chain.feed(0, 1, 1);
        assert!(!begun.closed_after(LONG), "the step has begun");
        Self { chain, ending }
    }
}

fn leased(pool: &Pool) -> Arc<Chain<u64>> {
    pool.chain(vec![Spec { name: "leased", room: 9, by: By::Lease }])
}

#[test]
fn a_pool_closed_while_idle_ends_its_threads_and_returns_clean() -> Tested {
    let started = Arc::new(AtomicU64::new(0));
    let ended = Arc::new(AtomicU64::new(0));
    let watching = (Arc::clone(&started), Arc::clone(&ended));
    let staffing = move |name: String, work: Task| {
        let (began, finished) = (Arc::clone(&watching.0), Arc::clone(&watching.1));
        spawned(&name, move || {
            began.fetch_add(1, Ordering::SeqCst);
            work();
            finished.fetch_add(1, Ordering::SeqCst);
        })
        .map(|_running| ())
    };
    let pool = Pool::paced(2, Arc::new(Still::default()), Naps::default(), &staffing)?;
    until(|| started.load(Ordering::SeqCst) == 2);
    let closed = pool.close();
    until(|| ended.load(Ordering::SeqCst) == 2);
    assert_eq!(closed, Ok(()));
    assert_eq!(pool.close(), Ok(()));
    assert_eq!(ended.load(Ordering::SeqCst), 2);
    Ok(())
}

#[test]
fn a_pool_closed_while_work_runs_waits_for_it_and_returns_clean() -> Tested {
    let ended = Arc::new(AtomicU64::new(0));
    let counting = Arc::clone(&ended);
    let staffing = move |name: String, work: Task| {
        let left = Arc::clone(&counting);
        spawned(&name, move || {
            work();
            left.fetch_add(1, Ordering::SeqCst);
        })
        .map(drop)
    };
    let pool = Arc::new(Pool::staffed(2, Arc::new(Still::default()), &staffing)?);
    let blocked = Arc::new(Latch::default());
    let begun = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let (latch, started, done) = (Arc::clone(&blocked), Arc::clone(&begun), Arc::clone(&finished));
    let step: Step<u64> = Box::new(move |_, _| {
        started.store(true, Ordering::SeqCst);
        latch.closed_after(Duration::from_secs(30));
        done.store(true, Ordering::SeqCst);
    });
    let chain = pool.chain(vec![Spec { name: "running", room: 1, by: By::Pool(step) }]);
    chain.feed(0, 1, 1);
    until(|| begun.load(Ordering::SeqCst));
    let asking = Arc::clone(&pool);
    let watch = Arc::clone(&finished);
    let (sender, receiver) = std::sync::mpsc::channel();
    let joining = std::thread::spawn(move || {
        let closed = asking.close();
        sender.send((closed, watch.load(Ordering::SeqCst))).map_err(|_error| "the test stopped listening")
    });
    until(|| ended.load(Ordering::SeqCst) == 1);
    blocked.release();
    let (clean, worked) = receiver.recv_timeout(Duration::from_secs(30))?;
    joining.join().map_err(|_error| "the closer unwound")??;
    assert_eq!((clean, worked), (Ok(()), true));
    Ok(())
}

#[test]
fn closing_a_pool_whose_work_never_ends_names_the_threads_that_stayed() -> Tested {
    let naps = Naps { idle: Duration::from_millis(1), patience: Duration::from_millis(5) };
    let stored: Arc<Mutex<Option<Task>>> = Arc::new(Mutex::new(None));
    let keeping = Arc::clone(&stored);
    let staffing = move |_: String, work: Task| {
        *locked(&keeping) = Some(work);
        Ok(())
    };
    let pool = Pool::paced(1, Arc::new(Still::default()), naps, &staffing)?;
    let blocked = Arc::new(Latch::default());
    let begun = Arc::new(AtomicBool::new(false));
    let (latch, started) = (Arc::clone(&blocked), Arc::clone(&begun));
    let step: Step<u64> = Box::new(move |_, _| {
        started.store(true, Ordering::SeqCst);
        latch.closed_after(Duration::from_secs(30));
    });
    let chain = pool.chain(vec![Spec { name: "stuck", room: 1, by: By::Pool(step) }]);
    chain.feed(0, 1, 1);
    let task = locked(&stored).take().ok_or("a stored task")?;
    let worker = spawned("sift-test-worker", task)?;
    until(|| begun.load(Ordering::SeqCst));
    let left = pool.close();
    blocked.release();
    worker.join().map_err(|_error| "the worker unwound")?;
    assert_eq!(left, Err(Stuck { names: vec!["sift-pool-0".to_owned()] }));
    let shown = Stuck { names: vec!["sift-pool-0".to_owned()] };
    assert_eq!(shown.to_string(), "the worker threads did not end in time: sift-pool-0");
    Ok(())
}

#[test]
fn a_chain_released_while_its_work_runs_is_let_go_only_when_that_work_has_ended() -> Tested {
    let pool = Arc::new(Pool::start(1, Arc::new(Still::default()))?);
    let blocked = Arc::new(Latch::default());
    let told: Arc<Mutex<Vec<&str>>> = Arc::default();
    let (latch, telling) = (Arc::clone(&blocked), Arc::clone(&told));
    let step: Step<u64> = Box::new(move |_, _| {
        locked(&telling).push("began");
        latch.closed_after(Duration::from_secs(30));
        locked(&telling).push("ended");
    });
    let chain = pool.chain(vec![Spec { name: "running", room: 1, by: By::Pool(step) }]);
    chain.feed(0, 1, 1);
    until(|| locked(&told).len() == 1);
    let returned = Arc::new(AtomicBool::new(false));
    let (asking, lined, noting, back) =
        (Arc::clone(&pool), Arc::clone(&chain), Arc::clone(&told), Arc::clone(&returned));
    let holders = Arc::strong_count(&chain);
    let releasing = std::thread::spawn(move || {
        let ended = asking.release(&lined);
        locked(&noting).push("released");
        back.store(true, Ordering::SeqCst);
        ended
    });
    until(|| Arc::strong_count(&chain) < holders || returned.load(Ordering::SeqCst));
    blocked.release();
    assert_eq!(releasing.join().map_err(|_error| "the releaser unwound")?, Ok(()));
    until(|| locked(&told).len() == 3);
    assert_eq!(*locked(&told), ["began", "ended", "released"]);
    pool.close()?;
    Ok(())
}

#[test]
fn a_release_gives_up_and_says_so_when_the_work_does_not_end_within_the_pools_patience() -> Tested {
    let naps = Naps { idle: Duration::from_millis(1), patience: Duration::from_millis(5) };
    let stored: Arc<Mutex<Option<Task>>> = Arc::new(Mutex::new(None));
    let keeping = Arc::clone(&stored);
    let staffing = move |_: String, work: Task| {
        *locked(&keeping) = Some(work);
        Ok(())
    };
    let pool = Pool::paced(1, Arc::new(Still::default()), naps, &staffing)?;
    let blocked = Arc::new(Latch::default());
    let told: Arc<Mutex<Vec<&str>>> = Arc::default();
    let (latch, telling) = (Arc::clone(&blocked), Arc::clone(&told));
    let step: Step<u64> = Box::new(move |_, _| {
        locked(&telling).push("began");
        latch.closed_after(Duration::from_secs(30));
        locked(&telling).push("ended");
    });
    let chain = pool.chain(vec![Spec { name: "stuck", room: 1, by: By::Pool(step) }]);
    chain.feed(0, 1, 1);
    let task = locked(&stored).take().ok_or("a stored task")?;
    let worker = spawned("sift-test-worker", task)?;
    until(|| locked(&told).len() == 1);
    let left = pool.release(&chain);
    let seen = locked(&told).clone();
    blocked.release();
    until(|| locked(&told).len() == 2);
    pool.close()?;
    worker.join().map_err(|_error| "the worker unwound")?;
    assert_eq!(left, Err(Unended { after: Duration::from_millis(5) }));
    assert_eq!(pool.release(&chain), Ok(()));
    assert_eq!(seen, ["began"]);
    Ok(())
}

#[test]
fn an_urgent_caller_does_its_own_jobs_though_the_pool_is_closed_between_them() -> Tested {
    let clock = Arc::new(Still::default());
    let pool = Arc::new(Pool::start(0, Arc::<Still>::clone(&clock))?);
    let ran = Arc::new(AtomicU64::new(0));
    let closing = Arc::clone(&pool);
    let first: Job<bool> = Box::new(move || closing.close().is_ok());
    let counted = |_| {
        let ran = Arc::clone(&ran);
        let job: Job<bool> = Box::new(move || ran.fetch_add(1, Ordering::SeqCst) < 2);
        job
    };
    let jobs = std::iter::once(first).chain((0..2).map(counted)).collect();
    assert_eq!(pool.urgent(jobs), vec![Ok(true); 3]);
    assert_eq!(ran.load(Ordering::SeqCst), 2);
    Ok(())
}

#[test]
fn a_pool_that_closes_or_is_dropped_stops_its_chains_and_ends_the_wait_for_them() -> Tested {
    for dropped in [false, true] {
        let clock = Arc::new(Watching::default());
        let pool = Pool::start(1, Arc::<Watching>::clone(&clock))?;
        let chain = leased(&pool);
        chain.feed(0, 1, 1);
        let out = chain.lease(0, LONG, &|_, _| true).ok_or("a lease")?;
        let watched = Arc::clone(&chain);
        let waiter = waiting(&clock, move || watched.wait_dry(HOUR));
        let closed = if dropped { Ok(()) } else { pool.close() };
        drop(pool);
        assert_eq!((closed, waiter.join().ok()), (Ok(()), Some(false)), "dropped: {dropped}");
        assert_eq!((chain.stopped(), chain.broken()), (Some(Stop::Closed), Some(CLOSED.to_owned())));
        drop(out);
        assert!(chain.wait_dry(HOUR), "what comes back to a stopped chain is dropped");
    }
    Ok(())
}

#[test]
fn a_close_that_gives_up_on_a_step_stops_its_chain_while_the_step_is_still_out() -> Tested {
    let clock = Arc::new(Watching::default());
    let naps = Naps { idle: Duration::from_millis(1), patience: Duration::from_millis(5) };
    let shared: Arc<dyn Clock> = Arc::<Watching>::clone(&clock);
    let pool = Pool::paced(1, shared, naps, &|name, work| spawned(&name, work).map(drop))?;
    let out = Out::of(&pool);
    let watched = Arc::clone(&out.chain);
    let waiter = waiting(&clock, move || watched.wait_dry(HOUR));
    assert_eq!(pool.close(), Err(Stuck { names: vec!["sift-pool-0".to_owned()] }));
    assert_eq!((waiter.join().ok(), out.chain.stopped()), (Some(false), Some(Stop::Closed)));
    out.ending.release();
    until(|| dry(&out.chain));
    assert_eq!(out.chain.stopped(), Some(Stop::Closed));
    Ok(())
}

#[test]
fn a_chain_made_on_a_closed_pool_is_broken_from_the_start_and_takes_no_unit() -> Tested {
    let pool = Pool::start(1, Arc::new(Still::default()))?;
    pool.close()?;
    let chain = leased(&pool);
    chain.feed(0, 1, 1);
    assert_eq!((chain.stopped(), dry(&chain)), (Some(Stop::Closed), true));
    assert_eq!(pool.release(&chain), Ok(()));
    Ok(())
}

#[test]
fn a_pool_that_closes_leaves_alone_what_was_dismissed_and_the_reason_of_what_was_broken() -> Tested {
    let pool = Pool::start(1, Arc::new(Still::default()))?;
    let breaking: Step<u64> = Box::new(|_, _| std::panic::resume_unwind(Box::new("it broke before")));
    let broken = pool.chain(vec![Spec { name: "breaking", room: 9, by: By::Pool(breaking) }]);
    broken.feed(0, 1, 1);
    until(|| dry(&broken));
    let dismissed = leased(&pool);
    pool.dismiss(&dismissed);
    pool.close()?;
    assert_eq!([broken.stopped(), dismissed.stopped()], [Some(Stop::Broke("it broke before".to_owned())), None]);
    assert_eq!([broken.broken().as_deref(), dismissed.broken().as_deref()], [Some("it broke before"), None]);
    Ok(())
}

#[test]
fn a_break_ends_the_wait_for_its_chain_though_a_step_is_still_out() -> Tested {
    let clock = Arc::new(Watching::default());
    let pool = Pool::start(1, Arc::<Watching>::clone(&clock))?;
    let out = Out::of(&pool);
    let watched = Arc::clone(&out.chain);
    let waiter = waiting(&clock, move || watched.wait_dry(HOUR));
    out.chain.feed(7, 1, 1);
    assert_eq!(waiter.join().ok(), Some(false));
    assert!(!dry(&out.chain), "the step is still out");
    out.ending.release();
    pool.close()?;
    Ok(())
}
