use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::Deadline;
use sift_sched::chain::{By, Chain, Emit, Spec, Tally, Unit};
use sift_sched::pool::{Job, Naps, Pool, spawned};
use sift_testkit::clock::{Still, until};
use sift_testkit::latch::Latch;

type Tested = Result<(), Box<dyn std::error::Error>>;

const MILLI: Duration = Duration::from_millis(1);
const HOUR: Duration = Duration::from_secs(3_600);

fn chain(pool: &Pool, sink: &Arc<Mutex<Vec<u64>>>, room: u64) -> Arc<Chain<u64>> {
    let sink = Arc::clone(sink);
    pool.chain(vec![
        Spec { name: "outside", room: 100, by: By::Lease },
        Spec { name: "collect", room, by: By::Pool(Box::new(move |item, _| locked(&sink).push(item))) },
    ])
}

fn items(units: &[Unit<u64>]) -> Vec<u64> {
    units.iter().map(|unit| unit.item).collect()
}

fn units(pairs: &[[u64; 2]]) -> Vec<Unit<u64>> {
    pairs.iter().map(|[item, weight]| Unit { item: *item, weight: *weight }).collect()
}

fn leased(chain: &Arc<Chain<u64>>, place: usize) -> Option<Vec<u64>> {
    chain.lease(place, MILLI, &within(100)).map(|lease| items(lease.units()))
}

fn within(most: u64) -> impl Fn(&[Unit<u64>], &Unit<u64>) -> bool {
    move |taken, next| taken.iter().fold(next.weight, |total, unit| total.saturating_add(unit.weight)) <= most
}

#[test]
fn a_leased_stage_hands_its_units_in_order_to_whoever_takes_them() -> Tested {
    let clock = Arc::new(Still::default());
    let pool = Pool::start(1, Arc::<Still>::clone(&clock))?;
    let collected = Arc::new(Mutex::new(Vec::new()));
    let chain = chain(&pool, &collected, 100);
    (1..=5).for_each(|item| chain.feed(0, item, item));
    assert!(!chain.wait_dry(Duration::from_millis(30)));
    assert_eq!(locked(&collected).len(), 0);
    let lease = chain.lease(0, MILLI, &within(6)).ok_or("a lease")?;
    assert_eq!(items(lease.units()), [1, 2, 3]);
    clock.advance(MILLI * 4);
    lease.finish(units(&[[10, 1], [20, 1]]));
    until(|| locked(&collected).len() == 2);
    assert_eq!(*locked(&collected), [10, 20]);
    let alone = chain.lease(0, MILLI, &within(0)).ok_or("the next unit alone")?;
    assert_eq!(items(alone.units()), [4]);
    drop(alone);
    let rest = chain.lease(0, MILLI, &within(100)).ok_or("the rest")?;
    assert_eq!(items(rest.units()), [4, 5]);
    assert!(!chain.wait_dry(MILLI));
    rest.finish(Vec::new());
    until(|| chain.wait_dry(MILLI));
    let milli = Duration::from_millis;
    let zero = Duration::ZERO;
    let outside = Tally { units: 5, work: milli(4), busy: milli(4), ready: zero, starved: zero, blocked: zero };
    let collect = Tally { units: 2, work: zero, busy: zero, ready: zero, starved: milli(4), blocked: zero };
    assert_eq!(chain.report().iter().map(|stage| stage.tally).collect::<Vec<_>>(), [outside, collect]);
    pool.close()?;
    Ok(())
}

#[test]
fn nothing_is_leased_from_an_empty_stage_a_pool_stage_or_before_a_full_one() -> Tested {
    let clock = Arc::new(Still::default());
    let pool = Pool::start(0, clock)?;
    let collected = Arc::new(Mutex::new(Vec::new()));
    let chain = chain(&pool, &collected, 1);
    assert_eq!(leased(&chain, 0), None);
    assert_eq!(leased(&chain, 7), None);
    chain.feed(0, 1, 1);
    chain.feed(0, 2, 1);
    let first = chain.lease(0, MILLI, &within(1)).ok_or("the first unit")?;
    first.finish(units(&[[9, 1]]));
    assert_eq!(leased(&chain, 0), None);
    assert_eq!(leased(&chain, 1), None);
    assert_eq!(locked(&collected).len(), 0);
    pool.close()?;
    Ok(())
}

#[test]
fn nothing_is_leased_while_a_request_lives() -> Tested {
    let clock = Arc::new(Still::default());
    let pool = Arc::new(Pool::start(0, Arc::<Still>::clone(&clock))?);
    let chain = chain(&pool, &Arc::new(Mutex::new(Vec::new())), 100);
    chain.feed(0, 1, 1);
    let (started, release) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (began, freed, asking) = (Arc::clone(&started), Arc::clone(&release), Arc::clone(&pool));
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(20));
    let request = std::thread::spawn(move || {
        let job: Job<u64> = Box::new(move || {
            began.store(true, Ordering::SeqCst);
            until(|| freed.load(Ordering::SeqCst));
            1
        });
        asking.urgent(deadline, vec![job])
    });
    until(|| started.load(Ordering::SeqCst));
    assert_eq!(leased(&chain, 0), None);
    release.store(true, Ordering::SeqCst);
    assert_eq!(request.join().ok(), Some(vec![Ok(1)]));
    assert_eq!(chain.lease(0, MILLI, &within(100)).map(|lease| items(lease.units())), Some(vec![1]));
    pool.close()?;
    Ok(())
}

#[test]
fn a_waiting_taker_is_woken_by_new_work() -> Tested {
    let clock = Arc::new(Still::default());
    let pool = Pool::start(0, clock)?;
    let chain = chain(&pool, &Arc::new(Mutex::new(Vec::new())), 100);
    let waiting = Arc::clone(&chain);
    let taker = std::thread::spawn(move || {
        let lease = waiting.lease(0, Duration::from_secs(3600), &within(100));
        lease.map(|lease| items(lease.units()))
    });
    Latch::default().closed_after(MILLI * 20);
    chain.feed(0, 8, 1);
    assert_eq!(taker.join().ok(), Some(Some(vec![8])));
    pool.close()?;
    Ok(())
}

#[test]
fn a_halted_chain_drops_what_is_queued_and_takes_nothing_more() -> Tested {
    let clock = Arc::new(Still::default());
    let pool = Pool::start(0, clock)?;
    let collected = Arc::new(Mutex::new(Vec::new()));
    let chain = chain(&pool, &collected, 100);
    (1..=4).for_each(|item| chain.feed(0, item, 1));
    let out = chain.lease(0, MILLI, &within(1)).ok_or("a lease")?;
    chain.halt();
    assert!(!chain.wait_dry(MILLI), "the leased unit is still out");
    out.finish(units(&[[9, 1]]));
    assert!(chain.wait_dry(MILLI), "what the lease passed on is dropped");
    chain.feed(0, 5, 1);
    assert!(chain.wait_dry(MILLI), "a halted chain takes no new unit");
    assert_eq!(leased(&chain, 0), None);
    assert_eq!(locked(&collected).len(), 0);
    pool.close()?;
    Ok(())
}

#[test]
fn a_lease_given_back_after_a_halt_is_not_queued_again() -> Tested {
    let clock = Arc::new(Still::default());
    let pool = Pool::start(0, clock)?;
    let collected = Arc::new(Mutex::new(Vec::new()));
    let chain = chain(&pool, &collected, 100);
    chain.feed(0, 1, 1);
    let out = chain.lease(0, MILLI, &within(1)).ok_or("a lease")?;
    chain.halt();
    drop(out);
    assert!(chain.wait_dry(MILLI));
    assert_eq!(leased(&chain, 0), None);
    pool.close()?;
    Ok(())
}

#[test]
fn leases_of_mixed_weights_hold_units_of_like_weight_and_always_the_oldest() -> Tested {
    let clock = Arc::new(Still::default());
    let pool = Pool::start(1, clock)?;
    let collected = Arc::new(Mutex::new(Vec::new()));
    let chain = chain(&pool, &collected, 100);
    let weight = |item: u64| if item.is_multiple_of(2) { 300 } else { 10 };
    (0..60).for_each(|item| chain.feed(0, item, weight(item)));
    let padded = |taken: &[Unit<u64>], next: &Unit<u64>| {
        let heaviest = taken.iter().map(|unit| unit.weight).max().unwrap_or(0).max(next.weight);
        u64::try_from(taken.len()).unwrap_or(u64::MAX).saturating_add(1).saturating_mul(heaviest) <= 3_000
    };
    let (mut slots, mut real, mut left) = (0, 0, (0..60).collect::<Vec<u64>>());
    while let Some(lease) = chain.lease(0, MILLI, &padded) {
        let taken = items(lease.units());
        let heaviest = taken.iter().map(|item| weight(*item)).max().unwrap_or(0);
        slots += u64::try_from(taken.len())? * heaviest;
        real += taken.iter().map(|item| weight(*item)).sum::<u64>();
        assert_eq!(taken.first(), left.first(), "the oldest unit leaves with the batch");
        left.retain(|item| !taken.contains(item));
        lease.finish(Vec::new());
    }
    assert_eq!(left, Vec::<u64>::new());
    assert_eq!(real, 30 * 10 + 30 * 300);
    assert!(slots * 100 <= real * 105, "{slots} slots computed for {real} real ones");
    pool.close()?;
    Ok(())
}

#[test]
fn a_stage_that_is_not_leased_refuses_a_lease_at_once_rather_than_after_its_patience() -> Tested {
    let pool = Pool::start(0, Arc::new(Still::default()))?;
    let chain = chain(&pool, &Arc::new(Mutex::new(Vec::new())), 100);
    chain.feed(1, 5, 1);
    assert_eq!(chain.lease(1, Duration::from_secs(30), &within(100)).map(|lease| items(lease.units())), None);
    pool.close()?;
    Ok(())
}

#[test]
fn a_dropped_pool_lets_go_of_the_chains_it_was_never_asked_to_release() -> Tested {
    let pool = Pool::start(2, Arc::new(Still::default()))?;
    let chain = chain(&pool, &Arc::new(Mutex::new(Vec::new())), 100);
    drop(pool);
    until(|| Arc::strong_count(&chain) == 1);
    assert_eq!(Arc::strong_count(&chain), 1);
    Ok(())
}

#[test]
fn a_taker_is_woken_by_units_that_come_back_from_a_lease_that_was_dropped() -> Tested {
    let pool = Pool::start(0, Arc::new(Still::default()))?;
    let chain = chain(&pool, &Arc::new(Mutex::new(Vec::new())), 100);
    chain.feed(0, 8, 1);
    let out = chain.lease(0, MILLI, &within(100)).ok_or("a lease")?;
    let waiting = Arc::clone(&chain);
    let taker = std::thread::spawn(move || waiting.lease(0, HOUR, &within(100)).map(|lease| items(lease.units())));
    Latch::default().closed_after(MILLI * 20);
    drop(out);
    assert_eq!(taker.join().ok(), Some(Some(vec![8])));
    pool.close()?;
    Ok(())
}

#[test]
fn a_lease_ends_at_the_first_unit_that_does_not_fit_though_one_further_off_would() -> Tested {
    let pool = Pool::start(0, Arc::new(Still::default()))?;
    let chain = chain(&pool, &Arc::new(Mutex::new(Vec::new())), 100);
    for unit in units(&[[1, 10], [2, 11], [3, 12], [4, 13]]) {
        chain.feed(0, unit.item, unit.weight);
    }
    let lease = chain.lease(0, MILLI, &|_, next| next.weight != 12).ok_or("a lease")?;
    assert_eq!(items(lease.units()), [1, 2]);
    drop(lease);
    pool.close()?;
    Ok(())
}

#[test]
fn a_unit_taken_from_a_full_stage_wakes_whoever_waits_for_the_stage_before_it() -> Tested {
    let pool = Pool::start(0, Arc::new(Still::default()))?;
    let chain = pool
        .chain(vec![Spec { name: "first", room: 100, by: By::Lease }, Spec { name: "second", room: 1, by: By::Lease }]);
    (0..2).for_each(|place| chain.feed(place, 7, 1));
    let waiting = Arc::clone(&chain);
    let taker = std::thread::spawn(move || waiting.lease(0, HOUR, &within(100)).map(|lease| items(lease.units())));
    Latch::default().closed_after(MILLI * 20);
    let out = chain.lease(1, MILLI, &within(100)).ok_or("a lease")?;
    assert_eq!(taker.join().ok(), Some(Some(vec![7])));
    drop(out);
    pool.close()?;
    Ok(())
}

#[test]
fn a_unit_taken_from_a_full_stage_wakes_a_thread_for_the_stage_before_it() -> Tested {
    let naps = Naps { idle: HOUR, patience: HOUR };
    let pool = Pool::paced(1, Arc::new(Still::default()), naps, &|name, work| spawned(&name, work).map(drop))?;
    let made = Arc::new(Mutex::new(Vec::new()));
    let making = Arc::clone(&made);
    let passing = Box::new(move |item: u64, emit: &mut Emit<u64>| {
        locked(&making).push(item);
        emit.on(item, 1);
    });
    let chain = pool.chain(vec![
        Spec { name: "make", room: 100, by: By::Pool(passing) },
        Spec { name: "outside", room: 1, by: By::Lease },
    ]);
    (1..=2).for_each(|item| chain.feed(0, item, 1));
    let lease = chain.lease(1, HOUR, &within(100)).ok_or("the first unit")?;
    until(|| locked(&made).len() == 2);
    assert_eq!((items(lease.units()), locked(&made).clone()), (vec![1], vec![1, 2]));
    drop(lease);
    pool.close()?;
    Ok(())
}
