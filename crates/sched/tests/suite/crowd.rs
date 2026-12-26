use std::hint::spin_loop;
use std::panic::resume_unwind;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::help::Stint;
use sift_core::time::Deadline;
use sift_sched::chain::{By, Spec};
use sift_sched::pool::{Job, Pool};
use sift_testkit::clock::{Still, until};
use sift_testkit::latch::Latch;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;
type Runs = Arc<Mutex<Vec<String>>>;

const WORKERS: usize = 3;
const CALLERS: u64 = 8;
const ROUNDS: usize = 120;
const JOBS: usize = 5;
const STINTS: usize = 40;
const MOST_SPINS: u64 = 640;
const LONG: Duration = Duration::from_secs(30);

fn runner() -> String {
    thread::current().name().unwrap_or("nobody").to_owned()
}

fn told(runs: &Runs, spins: u64) -> impl FnOnce() + Send + use<> {
    let runs = Arc::clone(runs);
    move || {
        locked(&runs).push(runner());
        (0..spins).for_each(|_| spin_loop());
    }
}

fn astray(jobs: &[Runs], caller: &str) -> Vec<String> {
    let runs = jobs.iter().map(|runs| locked(runs).clone());
    let wrong = runs.filter(|by| !matches!(by.as_slice(), [one] if one == caller || one.starts_with("sift-pool-")));
    wrong.map(|by| format!("a job of {caller} was run by {by:?}")).collect()
}

fn ask(pool: &Pool, number: u64) -> Vec<String> {
    let clock = Still::default();
    let (caller, helpers, mut seeded) = (runner(), pool.spare(), Seeded::new(number));
    let mut wrong = Vec::new();
    for round in 0..ROUNDS {
        let jobs: Vec<Runs> = (0..JOBS).map(|_| Runs::default()).collect();
        let mut work = jobs.iter().map(|runs| told(runs, seeded.below(MOST_SPINS)));
        if round.is_multiple_of(2) {
            let asked: Vec<Job<()>> = work.map(|job| -> Job<()> { Box::new(job) }).collect();
            let answers = pool.urgent(Deadline::within(&clock, LONG), asked);
            assert_eq!(answers, vec![Ok(()); JOBS]);
        } else {
            let stints: Vec<Stint> = work.by_ref().map(|job| -> Stint { Box::new(job) }).collect();
            assert_eq!(helpers.share(stints), Ok(()));
        }
        wrong.extend(astray(&jobs, &caller));
    }
    wrong
}

#[test]
fn callers_at_once_each_return_once_their_own_jobs_ran_once_and_do_none_of_the_others() -> Tested {
    let pool = Pool::start(WORKERS, Arc::new(Still::default()))?;
    let wrong = thread::scope(|scope| -> std::io::Result<Vec<String>> {
        let pool = &pool;
        let call = |number: u64| {
            let named = thread::Builder::new().name(format!("caller-{number}"));
            named.spawn_scoped(scope, move || ask(pool, number))
        };
        let calling = (0..CALLERS).map(call).collect::<std::io::Result<Vec<_>>>()?;
        let ended = calling.into_iter().map(|caller| caller.join().unwrap_or_else(|panic| resume_unwind(panic)));
        Ok(ended.flatten().collect())
    })?;
    assert_eq!(wrong, Vec::<String>::new());
    pool.close()?;
    Ok(())
}

#[derive(Default)]
struct Closing {
    begun: AtomicUsize,
    near: Latch,
}

fn held(closing: &Arc<Closing>, work: impl FnOnce() + Send + 'static) -> Stint {
    let closing = Arc::clone(closing);
    Box::new(move || {
        closing.begun.fetch_add(1, Ordering::SeqCst);
        closing.near.closed_after(LONG);
        work();
    })
}

fn share(pool: &Pool, seed: u64, closing: &Arc<Closing>) {
    let mut seeded = Seeded::new(seed);
    let jobs: Vec<Runs> = (0..STINTS).map(|_| Runs::default()).collect();
    let stints = jobs.iter().map(|runs| held(closing, told(runs, seeded.below(MOST_SPINS)))).collect();
    let whole = pool.spare().share(stints).is_ok();
    let ran: Vec<usize> = jobs.iter().map(|runs| locked(runs).len()).collect();
    let twice = ran.iter().filter(|runs| **runs > 1).count();
    assert_eq!((ran.iter().all(|runs| *runs == 1), twice), (whole, 0), "{ran:?}");
}

#[test]
fn callers_of_shared_work_all_return_when_the_pool_closes_meanwhile_and_say_what_was_not_done() -> Tested {
    for round in 0..20 {
        let pool = Pool::start(WORKERS, Arc::new(Still::default()))?;
        let closing = Arc::new(Closing::default());
        let closed = thread::scope(|scope| {
            let (pool, closing) = (&pool, &closing);
            (0..CALLERS).for_each(|number| drop(scope.spawn(move || share(pool, round * CALLERS + number, closing))));
            until(|| closing.begun.load(Ordering::SeqCst) > WORKERS);
            closing.near.release();
            pool.close()
        });
        assert_eq!(closed.map_err(|stuck| stuck.to_string()), Ok(()));
    }
    Ok(())
}

#[test]
fn a_chain_with_work_is_served_while_the_chain_before_it_has_none() -> Tested {
    let pool = Pool::start(1, Arc::new(Still::default()))?;
    let plan = || vec![Spec { name: "count", room: 1, by: By::Pool(Box::new(|_: u64, _| {})) }];
    let (idle, busy) = (pool.chain(plan()), pool.chain(plan()));
    busy.feed(0, 1, 1);
    assert!(busy.wait_dry(Duration::from_secs(8)), "the second chain was not served");
    assert_eq!([idle, busy].map(|chain| chain.report().iter().map(|stage| stage.tally.units).sum::<u64>()), [0, 1]);
    pool.close()?;
    Ok(())
}
