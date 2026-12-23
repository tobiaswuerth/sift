use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::time::{Clock, Moment};
use sift_sched::chain::{By, Chain, Spec, Step};
use sift_sched::pool::{Naps, Pool, Unended, spawned};
use sift_testkit::clock::Ticking;
use sift_testkit::latch::Latch;

type Tested = Result<(), Box<dyn std::error::Error>>;

const LEAP: Duration = Duration::from_secs(61);
const NEVER: u64 = u64::MAX;

struct Leaping {
    ticking: Ticking,
    reads: AtomicU64,
    opening: AtomicU64,
    latch: Latch,
}

impl Leaping {
    fn new() -> Arc<Self> {
        let ticking = Ticking::default();
        ticking.tick(LEAP);
        Arc::new(Self { ticking, reads: AtomicU64::new(0), opening: AtomicU64::new(NEVER), latch: Latch::default() })
    }

    fn open_after(&self, reads: u64) {
        self.reads.store(0, Ordering::SeqCst);
        self.opening.store(reads, Ordering::SeqCst);
    }
}

impl Clock for Leaping {
    fn now(&self) -> Moment {
        if self.reads.fetch_add(1, Ordering::SeqCst) == self.opening.load(Ordering::SeqCst) {
            self.latch.release();
        }
        self.ticking.now()
    }

    fn rest(&self, span: Duration) {
        self.ticking.rest(span);
    }
}

fn busy(pool: &Pool, clock: &Arc<Leaping>) -> Arc<Chain<u64>> {
    let (began, blocked) = (Arc::new(Latch::default()), Arc::clone(clock));
    let beginning = Arc::clone(&began);
    let step: Step<u64> = Box::new(move |_, _| {
        beginning.release();
        blocked.latch.closed_after(Duration::from_secs(8));
    });
    let chain = pool.chain(vec![Spec { name: "running", room: 1, by: By::Pool(step) }]);
    chain.feed(0, 1, 1);
    began.closed_after(Duration::from_secs(8));
    chain
}

#[test]
fn a_release_waits_for_work_that_ends_in_time_though_the_clock_leaps_at_every_look() -> Tested {
    let clock = Leaping::new();
    let pool = Pool::start(1, Arc::<Leaping>::clone(&clock))?;
    let chain = busy(&pool, &clock);
    clock.open_after(2);
    assert_eq!(pool.release(&chain), Ok(()));
    pool.close()?;
    Ok(())
}

#[test]
fn a_pool_that_closes_waits_for_work_that_ends_in_time_though_the_clock_leaps_at_every_look() -> Tested {
    let clock = Leaping::new();
    let pool = Pool::start(1, Arc::<Leaping>::clone(&clock))?;
    let chain = busy(&pool, &clock);
    clock.open_after(2);
    assert_eq!(pool.close(), Ok(()));
    pool.dismiss(&chain);
    Ok(())
}

#[test]
fn a_release_gives_up_after_the_naps_that_fill_its_patience_however_far_the_clock_leaps() -> Tested {
    let clock = Leaping::new();
    let naps = Naps { idle: Duration::from_millis(8), patience: Duration::from_millis(40) };
    let pool = Pool::paced(1, Arc::<Leaping>::clone(&clock), naps, &|name, work| spawned(&name, work).map(drop))?;
    let chain = busy(&pool, &clock);
    clock.open_after(NEVER);
    let given_up = pool.release(&chain);
    let looks = clock.reads.load(Ordering::SeqCst);
    clock.latch.release();
    assert_eq!((given_up, looks), (Err(Unended { after: Duration::from_millis(40) }), 9));
    Ok(())
}
