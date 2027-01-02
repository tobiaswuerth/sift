use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sift_sched::chain::{By, Chain, Spec, dry, rouse, wait_roused};
use sift_sched::pool::{Pool, alongside};
use sift_testkit::clock::{Still, until};
use sift_testkit::seeded::Seeded;

use crate::watching::Watching;

type Tested = Result<(), Box<dyn std::error::Error>>;

const HOUR: Duration = Duration::from_secs(3_600);
const MILLI: Duration = Duration::from_millis(1);
const LONG: Duration = Duration::from_secs(5);
const CALLERS: u64 = 4;
const ROUNDS: usize = 250;
const CALLS: usize = 1_000;

#[test]
fn a_step_that_rouses_ends_one_wait_and_the_next_lasts_until_the_chain_is_dry() -> Tested {
    let clock = Arc::new(Watching::default());
    let pool = Pool::start(1, Arc::<Watching>::clone(&clock))?;
    let chain = pool.chain(vec![
        Spec { name: "outside", room: 100, by: By::Lease },
        Spec { name: "rousing", room: 100, by: By::Pool(Box::new(|_, emit| emit.rouse())) },
    ]);
    chain.feed(0, 1, 1);
    let lease = chain.lease(0, MILLI, &|_, _| true).ok_or("a lease")?;
    chain.feed(1, 2, 1);
    assert!(!dry(&chain));
    assert!(!chain.wait_dry(HOUR));
    let own = std::thread::current().id();
    let before = clock.reads(own);
    let late = || {
        clock.waits_since(own, before);
        lease.finish(Vec::new());
    };
    assert!(alongside("sift-beside", vec![late], |_refused| chain.wait_dry(HOUR)).main);
    assert!(dry(&chain));
    pool.close()?;
    Ok(())
}

fn idle(pool: &Pool) -> Arc<Chain<u64>> {
    pool.chain(vec![Spec { name: "only", room: 100, by: By::Pool(Box::new(|_, _| {})) }])
}

#[test]
fn a_chain_roused_from_outside_ends_one_wait_though_it_is_dry_and_the_next_lasts_its_span() -> Tested {
    let clock = Arc::new(Watching::default());
    let pool = Pool::start(1, Arc::<Watching>::clone(&clock))?;
    let chain = idle(&pool);
    let own = std::thread::current().id();
    let before = clock.reads(own);
    let late = || {
        clock.waits_since(own, before);
        rouse(&chain);
    };
    assert!(alongside("sift-beside", vec![late], |_refused| wait_roused(&chain, HOUR)).main);
    assert!(!wait_roused(&chain, MILLI), "one rouse ends one wait");
    rouse(&chain);
    assert!(wait_roused(&chain, HOUR), "a rouse before the wait is kept for it");
    pool.close()?;
    Ok(())
}

#[test]
fn a_chain_roused_from_outside_ends_a_wait_for_it_to_run_dry() -> Tested {
    let pool = Pool::start(1, Arc::new(Watching::default()))?;
    let chain = pool.chain(vec![Spec { name: "outside", room: 100, by: By::Lease }]);
    chain.feed(0, 1, 1);
    rouse(&chain);
    assert!(!chain.wait_dry(HOUR), "it was roused and is not dry");
    assert!(!chain.wait_dry(MILLI), "the rouse is used up");
    assert!(!wait_roused(&chain, MILLI), "for either wait");
    pool.close()?;
    Ok(())
}

#[test]
fn a_chain_that_ran_dry_or_stopped_while_nobody_waited_says_so_to_the_next_who_waits_to_be_roused() -> Tested {
    let pool = Pool::start(1, Arc::new(Watching::default()))?;
    let chain = idle(&pool);
    chain.feed(0, 1, 1);
    until(|| dry(&chain));
    assert!(wait_roused(&chain, HOUR));
    assert!(!wait_roused(&chain, MILLI), "it has not worked since");
    chain.feed(0, 2, 1);
    assert!(chain.wait_dry(HOUR));
    assert!(!wait_roused(&chain, MILLI), "who waited for it to run dry has heard it");
    pool.close()?;
    assert!(wait_roused(&chain, HOUR) && wait_roused(&chain, HOUR), "a chain that stopped ends every wait");
    Ok(())
}

#[test]
fn no_rouse_is_lost_however_it_falls_against_the_wait_and_the_work() -> Tested {
    let pool = Pool::start(2, Arc::new(Still::default()))?;
    let (chain, asked, heard) = (idle(&pool), AtomicUsize::new(0), AtomicUsize::new(0));
    let call = |seeded: &mut Seeded| {
        let own = asked.fetch_add(1, Ordering::SeqCst).saturating_add(1);
        if seeded.below(2) == 0 {
            chain.feed(0, 1, 1);
        }
        rouse(&chain);
        until(|| heard.load(Ordering::SeqCst) >= own);
    };
    std::thread::scope(|scope| {
        for caller in 0..CALLERS {
            let (mut seeded, call) = (Seeded::new(caller), &call);
            scope.spawn(move || (0..ROUNDS).for_each(|_| call(&mut seeded)));
        }
        while heard.load(Ordering::SeqCst) < CALLS {
            assert!(wait_roused(&chain, LONG), "a rouse was lost");
            heard.store(asked.load(Ordering::SeqCst), Ordering::SeqCst);
        }
    });
    pool.close()?;
    assert_eq!(asked.load(Ordering::SeqCst), CALLS);
    Ok(())
}
