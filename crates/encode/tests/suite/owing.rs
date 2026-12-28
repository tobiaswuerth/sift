use std::time::Duration;

use sift_encode::{MOST_USED, ModelSeam, WorkOwed};
use sift_proto::asks::{EngineAsk, WorkWaits};

use crate::rig::{AgentEnd, Rig, Tested, alone, decoder, used};

const fn owed(by: u64, units: u64, worth: f64, head: f64, seconds: u64) -> WorkOwed {
    WorkOwed { units, worth, head, waited: Duration::from_secs(seconds), by }
}

const fn waits(units: u64, worth: f64, head: f64, waited_ms: u64) -> EngineAsk {
    EngineAsk::Waits(WorkWaits { model: 1, units, worth, head, waited_ms })
}

fn joined() -> Result<(Rig, AgentEnd), Box<dyn std::error::Error>> {
    let (desk, rig) = alone();
    let mut ends = rig.connected(&[&desk], &[used(1)])?;
    let agent = ends.pop().ok_or("an agent")?;
    Ok((rig, agent))
}

#[test]
fn the_work_of_two_passes_is_told_as_their_sum_and_an_ended_pass_is_taken_out() -> Tested {
    let (rig, mut agent) = joined()?;
    let model = decoder(&rig.agents, 1);
    model.owe(owed(1, 10, 2.0, 0.5, 1));
    assert_eq!(agent.asked()?, waits(10, 2.0, 0.5, 1_000));
    model.owe(owed(2, 5, 1.0, 0.25, 3));
    assert_eq!(agent.asked()?, waits(15, 3.0, 0.5, 3_000));
    model.owe(owed(1, 0, 0.0, 0.0, 0));
    assert_eq!(agent.asked()?, waits(5, 1.0, 0.25, 3_000));
    model.owe(owed(2, 0, 0.0, 0.0, 0));
    assert_eq!(agent.asked()?, waits(0, 0.0, 0.0, 0));
    Ok(())
}

#[test]
fn a_pass_beyond_the_most_that_are_kept_adds_nothing_while_a_kept_one_is_still_heard() -> Tested {
    const MOST_OWING: u64 = 64;
    assert_eq!(usize::try_from(MOST_OWING)?, sift_encode::agents::MOST_OWING);
    let (rig, mut agent) = joined()?;
    let model = decoder(&rig.agents, 1);
    for by in 1..=MOST_OWING {
        model.owe(owed(by, 1, 1.0, 1.0, 0));
        agent.asked()?;
    }
    model.owe(owed(MOST_OWING.saturating_add(1), 1, 1.0, 1.0, 0));
    model.owe(owed(1, 11, 1.0, 1.0, 0));
    assert_eq!(agent.asked()?, waits(74, 64.0, 1.0, 0));
    Ok(())
}

#[test]
fn rest_tells_nothing_while_its_check_says_the_engine_works() -> Tested {
    let (rig, mut agent) = joined()?;
    rig.agents.begin();
    assert_eq!(agent.asked()?, EngineAsk::Works { busy: true });
    rig.agents.rest(|| false);
    rig.agents.begin();
    rig.agents.seek(&[1]);
    assert_eq!(agent.asked()?, EngineAsk::Sought { models: vec![1] });
    rig.agents.rest(|| true);
    assert_eq!(agent.asked()?, EngineAsk::Works { busy: false });
    rig.agents.rest(|| true);
    rig.agents.seek(&[2]);
    assert_eq!(agent.asked()?, EngineAsk::Sought { models: vec![2] });
    Ok(())
}

#[test]
fn no_more_models_are_sought_than_an_engine_uses() -> Tested {
    let (rig, mut agent) = joined()?;
    let most = u32::try_from(MOST_USED)?;
    let many: Vec<u32> = (1..=most.saturating_add(1)).collect();
    rig.agents.seek(&many);
    assert_eq!(agent.asked()?, EngineAsk::Sought { models: (1..=most).collect() });
    Ok(())
}
