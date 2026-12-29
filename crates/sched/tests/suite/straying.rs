use std::sync::Arc;
use std::time::Duration;

use sift_sched::chain::{By, Emit, Spec, Unit};
use sift_sched::pool::Pool;
use sift_testkit::clock::Still;

type Tested = Result<(), Box<dyn std::error::Error>>;

const LONG: Duration = Duration::from_secs(8);
const NO_PLACE_ONE: &str = "a unit was fed to place 1, where its chain has no stage";

fn leased() -> Vec<Spec<u64>> {
    vec![Spec { name: "outside", room: 9, by: By::Lease }]
}

#[test]
fn a_unit_fed_to_a_place_without_a_stage_breaks_its_chain_and_says_where() -> Tested {
    let pool = Pool::start(0, Arc::new(Still::default()))?;
    let chain = pool.chain(leased());
    chain.feed(0, 1, 1);
    assert_eq!(chain.broken(), None);
    chain.feed(1, 2, 1);
    assert_eq!(chain.broken().as_deref(), Some(NO_PLACE_ONE));
    assert!(chain.wait_dry(LONG), "what was queued is dropped");
    chain.feed(7, 3, 1);
    assert_eq!(chain.broken().as_deref(), Some(NO_PLACE_ONE), "the first reason stands");
    Ok(())
}

#[test]
fn a_unit_handed_on_by_the_last_stage_breaks_its_chain() -> Tested {
    let pool = Pool::start(1, Arc::new(Still::default()))?;
    let passing = Box::new(|unit: u64, emit: &mut Emit<u64>| emit.on(unit, 1));
    let chain = pool.chain(vec![Spec { name: "last", room: 9, by: By::Pool(passing) }]);
    chain.feed(0, 1, 1);
    assert!(chain.wait_dry(LONG));
    assert_eq!(chain.broken().as_deref(), Some(NO_PLACE_ONE));
    pool.close()?;
    Ok(())
}

#[test]
fn a_lease_of_the_last_stage_that_ends_with_more_breaks_its_chain_and_one_without_does_not() -> Tested {
    let pool = Pool::start(0, Arc::new(Still::default()))?;
    let chain = pool.chain(leased());
    let mut told = Vec::new();
    for next in [Vec::new(), vec![Unit { item: 2, weight: 1 }]] {
        chain.feed(0, 1, 1);
        chain.lease(0, LONG, &|_, _| true).ok_or("a lease")?.finish(next);
        told.push(chain.broken());
    }
    assert_eq!(told, [None, Some(NO_PLACE_ONE.to_owned())]);
    assert_eq!(chain.report().iter().map(|stage| stage.tally.units).collect::<Vec<_>>(), [2]);
    Ok(())
}
