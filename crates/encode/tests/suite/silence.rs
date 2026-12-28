use std::time::Duration;

use sift_encode::{CallShape, ModelSeam, WorkerFault};
use sift_proto::asks::EngineAsk;

use crate::rig::{SILENCE, SILENT, Tested, alone, decoder, facts, loading_sign, text, used, write, written};

const ALMOST: Duration = Duration::from_millis(9_999);

#[test]
fn a_call_with_no_sign_for_ten_seconds_fails_and_is_asked_anew() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let pending = write(&model, 1)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    agent.call()?;
    rig.clock.advance(ALMOST);
    assert!(!pending.arrived(Duration::ZERO));
    rig.clock.advance(Duration::from_millis(1));
    assert!(pending.arrived(Duration::ZERO));
    assert_eq!(pending.finish(), Err(WorkerFault::Ended(SILENT.to_owned())));
    let again = write(&model, 1)?;
    let mut anew = desk.next()?;
    anew.assert_joining(&[used(1)])?;
    let id = anew.call()?.head.id;
    anew.answer(id, written("amber"))?;
    assert_eq!(again.finish()?, text("amber"));
    Ok(())
}

#[test]
fn a_sign_keeps_a_call_waiting() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let pending = write(&model, 1)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    agent.call()?;
    rig.clock.advance(ALMOST);
    agent.say(&loading_sign(1))?;
    agent.say(&facts(1, 8, 8, 2))?;
    sift_testkit::clock::until(|| model.standing().shape == CallShape { size: 8, rows: 8 });
    rig.clock.advance(ALMOST);
    assert!(!pending.arrived(Duration::ZERO));
    rig.clock.advance(Duration::from_millis(1));
    assert!(pending.arrived(Duration::ZERO));
    Ok(())
}

#[test]
fn a_call_after_a_long_rest_has_ten_seconds_before_it() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let first = write(&model, 1)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    agent.call()?;
    drop(first);
    assert_eq!(agent.asked()?, EngineAsk::Withdraw { id: 1 });
    rig.clock.advance(SILENCE.saturating_mul(360));
    let second = write(&model, 2)?;
    rig.clock.advance(ALMOST);
    assert!(!second.arrived(Duration::ZERO));
    assert_eq!(desk.joins(), 1);
    Ok(())
}
