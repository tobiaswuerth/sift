use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use sift_sched::chain::{By, Chain, Spec, Step};
use sift_sched::pool::Pool;
use sift_testkit::clock::{Still, until};

type Tested = Result<(), Box<dyn std::error::Error>>;

const MILLI: Duration = Duration::from_millis(1);
const ROOM: u64 = 2;

struct Yard {
    clock: Arc<Still>,
    pool: Pool,
    chain: Arc<Chain<u64>>,
    go: Arc<AtomicBool>,
}

fn building(by: fn(Step<u64>) -> By<u64>) -> Result<Yard, Box<dyn std::error::Error>> {
    let clock = Arc::new(Still::default());
    let pool = Pool::start(2, Arc::<Still>::clone(&clock))?;
    let (go, begun) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (gate, bell) = (Arc::clone(&go), Arc::clone(&begun));
    let build = by(Box::new(move |_, _| {
        bell.store(true, Ordering::SeqCst);
        until(|| gate.load(Ordering::SeqCst));
    }));
    let chain = pool.chain(vec![
        Spec { name: "draft", room: 100, by: By::Pool(Box::new(|item, emit| emit.on(item, 1))) },
        Spec { name: "build", room: ROOM, by: build },
    ]);
    chain.feed(1, 1, ROOM);
    until(|| begun.load(Ordering::SeqCst));
    Ok(Yard { clock, pool, chain, go })
}

fn units(chain: &Chain<u64>) -> Vec<u64> {
    chain.report().iter().map(|stage| stage.tally.units).collect()
}

#[test]
fn work_that_holds_its_room_keeps_the_stage_before_it_waiting_until_it_is_done() -> Tested {
    let Yard { clock, pool, chain, go } = building(By::PoolHolding)?;
    chain.feed(0, 2, 1);
    clock.advance(MILLI);
    let draft = chain.report().first().map(|stage| stage.tally.blocked);
    assert_eq!((draft, units(&chain)), (Some(MILLI), vec![0, 0]));
    go.store(true, Ordering::SeqCst);
    until(|| chain.wait_dry(MILLI));
    assert_eq!(units(&chain), [1, 2]);
    pool.close()?;
    Ok(())
}

#[test]
fn work_of_a_plain_stage_leaves_its_room_to_what_comes_next() -> Tested {
    let Yard { pool, chain, go, .. } = building(By::Pool)?;
    chain.feed(0, 2, 1);
    until(|| units(&chain) == [1, 0]);
    go.store(true, Ordering::SeqCst);
    until(|| chain.wait_dry(MILLI));
    assert_eq!(units(&chain), [1, 2]);
    pool.close()?;
    Ok(())
}

#[test]
fn a_full_queue_starts_no_further_unit_and_still_takes_what_every_running_one_hands_on() -> Tested {
    const THREADS: usize = 3;
    let pool = Pool::start(THREADS, Arc::new(Still::default()))?;
    let begun = Arc::new(AtomicUsize::new(0));
    let counting = Arc::clone(&begun);
    let widen: Step<u64> = Box::new(move |item, emit| {
        counting.fetch_add(1, Ordering::SeqCst);
        until(|| counting.load(Ordering::SeqCst) >= THREADS);
        (0..2).for_each(|part| emit.on(item * 10 + part, ROOM));
    });
    let chain = pool.chain(vec![
        Spec { name: "widen", room: 100, by: By::Pool(widen) },
        Spec { name: "outside", room: ROOM, by: By::Lease },
    ]);
    (1..=5).for_each(|item| chain.feed(0, item, 1));
    until(|| units(&chain) == [3, 0]);
    assert_eq!(begun.load(Ordering::SeqCst), THREADS, "no unit starts before a full queue");
    let lease = chain.lease(1, MILLI, &|_, _| true).ok_or("a lease")?;
    let weight = lease.units().iter().map(|unit| unit.weight).sum::<u64>();
    assert_eq!(weight, ROOM * 2 * 3, "the room is passed by what the three running units handed on");
    lease.finish(Vec::new());
    until(|| {
        chain.lease(1, MILLI, &|_, _| true).into_iter().for_each(|further| further.finish(Vec::new()));
        units(&chain) == [5, 10]
    });
    pool.close()?;
    Ok(())
}
