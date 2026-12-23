use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use sift_core::time::{Clock, Moment};
use sift_sched::chain::{By, Chain, Spec, Step};
use sift_sched::pool::{Naps, Pool, Stuck, Unended, spawned};
use sift_testkit::clock::{Still, Ticking, until};
use sift_testkit::latch::Latch;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

const PATIENCE: Duration = Duration::from_millis(20);
const SHORT: Naps = Naps { idle: Duration::from_millis(4), patience: PATIENCE };
const UNENDED: Unended = Unended { after: PATIENCE };
const MOST: Duration = Duration::from_secs(8);
const LEAP: Duration = Duration::from_secs(61);
const SOON: Duration = Duration::from_millis(30);

struct Falling {
    nanos: AtomicU64,
}

impl Default for Falling {
    fn default() -> Self {
        Self { nanos: AtomicU64::new(u64::MAX) }
    }
}

impl Clock for Falling {
    fn now(&self) -> Moment {
        Moment::at(self.nanos.fetch_sub(1 << 20, Ordering::SeqCst))
    }

    fn rest(&self, _span: Duration) {}
}

struct Busy {
    pool: Pool,
    chain: Arc<Chain<u64>>,
    done: Arc<Latch>,
    ended: Arc<AtomicBool>,
}

impl Busy {
    fn on(clock: Arc<dyn Clock>) -> Result<Self, Box<dyn std::error::Error>> {
        Self::working(clock, SHORT, MOST)
    }

    fn working(clock: Arc<dyn Clock>, naps: Naps, long: Duration) -> Result<Self, Box<dyn std::error::Error>> {
        let pool = Pool::paced(1, clock, naps, &|name, work| spawned(&name, work).map(drop))?;
        let (began, done, ended) = (Arc::new(Latch::default()), Arc::new(Latch::default()), Arc::default());
        let (beginning, ending, noting) = (Arc::clone(&began), Arc::clone(&done), Arc::clone(&ended));
        let step: Step<u64> = Box::new(move |_, _| {
            beginning.release();
            ending.closed_after(long);
            AtomicBool::store(&noting, true, Ordering::SeqCst);
        });
        let chain = pool.chain(vec![Spec { name: "running", room: 1, by: By::Pool(step) }]);
        chain.feed(0, 1, 1);
        began.closed_after(MOST);
        Ok(Self { pool, chain, done, ended })
    }
}

fn stepping(step: Duration) -> Arc<dyn Clock> {
    let clock = Ticking::default();
    clock.tick(step);
    Arc::new(clock)
}

fn clocks() -> [Arc<dyn Clock>; 3] {
    [Arc::new(Still::default()), Arc::new(Falling::default()), stepping(LEAP)]
}

#[test]
fn a_release_gives_up_on_work_that_goes_on_whatever_the_clock_does() -> Tested {
    for clock in clocks() {
        let busy = Busy::on(clock)?;
        assert_eq!(busy.pool.release(&busy.chain), Err(UNENDED));
        busy.done.release();
    }
    Ok(())
}

#[test]
fn a_pool_that_closes_gives_up_on_work_that_goes_on_whatever_the_clock_does() -> Tested {
    for clock in clocks() {
        let busy = Busy::on(clock)?;
        assert_eq!(busy.pool.close(), Err(Stuck { names: vec!["sift-pool-0".to_owned()] }));
        busy.done.release();
    }
    Ok(())
}

#[test]
fn a_chain_released_again_is_still_unended_while_its_step_runs_and_ended_after() -> Tested {
    let busy = Busy::on(stepping(Duration::from_millis(1)))?;
    assert_eq!([busy.pool.release(&busy.chain), busy.pool.release(&busy.chain)], [Err(UNENDED), Err(UNENDED)]);
    busy.done.release();
    until(|| busy.pool.release(&busy.chain).is_ok());
    assert_eq!(busy.pool.release(&busy.chain), Ok(()));
    Ok(())
}

#[test]
fn a_chain_dismissed_while_its_step_runs_is_unended_when_it_is_released() -> Tested {
    let busy = Busy::on(stepping(Duration::from_millis(1)))?;
    busy.pool.dismiss(&busy.chain);
    assert_eq!(busy.pool.release(&busy.chain), Err(UNENDED));
    busy.done.release();
    Ok(())
}

#[test]
fn a_pool_closed_again_gives_the_answer_of_its_first_close_though_the_work_has_ended_since() -> Tested {
    let busy = Busy::on(stepping(Duration::from_millis(1)))?;
    let stuck = || Err(Stuck { names: vec!["sift-pool-0".to_owned()] });
    assert_eq!(busy.pool.close(), stuck());
    busy.done.release();
    until(|| busy.pool.release(&busy.chain).is_ok());
    assert_eq!(busy.pool.close(), stuck());
    Ok(())
}

#[test]
fn a_release_and_a_close_wait_for_work_that_ends_in_time_whatever_the_clock_does() -> Tested {
    for clock in clocks() {
        let released = Busy::working(Arc::clone(&clock), Naps::default(), SOON)?;
        assert_eq!((released.pool.release(&released.chain), released.ended.load(Ordering::SeqCst)), (Ok(()), true));
        let closed = Busy::working(clock, Naps::default(), SOON)?;
        assert_eq!((closed.pool.close(), closed.ended.load(Ordering::SeqCst)), (Ok(()), true));
    }
    Ok(())
}

#[test]
fn the_naps_of_a_wait_double_up_to_the_longest_and_fill_its_patience() {
    let naps = Naps { idle: Duration::from_millis(8), patience: Duration::from_millis(40) };
    assert_eq!(naps.spans().collect::<Vec<_>>(), [1, 2, 4, 8, 8, 8, 8, 1].map(Duration::from_millis));
}

#[test]
fn the_naps_of_any_wait_are_none_empty_none_too_long_and_together_its_patience() {
    let mut random = Seeded::new(556);
    for _ in 0..200 {
        let idle = Duration::from_micros(random.below(20_000));
        let patience = Duration::from_micros(random.below(400_000));
        let spans: Vec<Duration> = Naps { idle, patience }.spans().collect();
        let longest = idle.max(Duration::from_millis(1));
        assert!(spans.iter().all(|span| !span.is_zero() && *span <= longest), "{idle:?} {patience:?}");
        assert_eq!(spans.iter().sum::<Duration>(), patience, "{idle:?}");
    }
}
