use std::sync::Arc;
use std::time::Duration;

use sift_sched::chain::{By, Spec, dry};
use sift_sched::pool::{Pool, alongside};
use sift_testkit::clock::Still;
use sift_testkit::latch::Latch;

type Tested = Result<(), Box<dyn std::error::Error>>;

const HOUR: Duration = Duration::from_secs(3_600);
const MILLI: Duration = Duration::from_millis(1);

#[test]
fn a_step_that_rouses_ends_one_wait_and_the_next_lasts_until_the_chain_is_dry() -> Tested {
    let pool = Pool::start(1, Arc::new(Still::default()))?;
    let chain = pool.chain(vec![
        Spec { name: "outside", room: 100, by: By::Lease },
        Spec { name: "rousing", room: 100, by: By::Pool(Box::new(|_, emit| emit.rouse())) },
    ]);
    chain.feed(0, 1, 1);
    let lease = chain.lease(0, MILLI, &|_, _| true).ok_or("a lease")?;
    chain.feed(1, 2, 1);
    assert!(!dry(&chain));
    assert!(!chain.wait_dry(HOUR));
    let late = move || {
        Latch::default().closed_after(MILLI * 50);
        lease.finish(Vec::new());
    };
    assert!(alongside("sift-beside", vec![late], |_refused| chain.wait_dry(HOUR)).main);
    assert!(dry(&chain));
    pool.close()?;
    Ok(())
}
