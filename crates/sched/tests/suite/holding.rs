use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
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
