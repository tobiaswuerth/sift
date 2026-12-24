use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::Deadline;
use sift_sched::chain::{By, Spec, Step};
use sift_sched::pool::{Job, Naps, Pool, Stuck, Task, Unended, spawned};
use sift_testkit::clock::{Still, until};
use sift_testkit::latch::Latch;

type Tested = Result<(), Box<dyn std::error::Error>>;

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
    assert_eq!(pool.urgent(Deadline::within(clock.as_ref(), Duration::from_secs(30)), jobs), vec![Ok(true); 3]);
    assert_eq!(ran.load(Ordering::SeqCst), 2);
    Ok(())
}
