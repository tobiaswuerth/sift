use std::time::Duration;

use sift_core::held::locked;
use sift_encode::{WorkerFault, probe_links};
use sift_proto::agent::AgentTold;
use sift_proto::asks::EngineAsk;

use crate::rig::{AgentEnd, Door, Rig, Tested, facts, host, rig, used};
use crate::standby::unable;

fn sought(models: &[u32]) -> EngineAsk {
    EngineAsk::Sought { models: models.to_vec() }
}

struct Pair {
    rig: Rig,
    one: AgentEnd,
    other: AgentEnd,
}

fn pair() -> Result<Pair, Box<dyn std::error::Error>> {
    let (first, desk) = host("first");
    let (second, bench) = host("second");
    let uses = [used(1), used(2)];
    let rig = rig(vec![desk, bench], uses.to_vec());
    let mut ends = rig.connected(&[&first, &second], &uses)?.into_iter();
    let (one, other) = (ends.next().ok_or("the first")?, ends.next().ok_or("the second")?);
    Ok(Pair { rig, one, other })
}

#[test]
fn a_wish_for_a_model_goes_to_the_agent_that_serves_it_and_to_every_agent_where_none_does() -> Tested {
    let Pair { rig, mut one, mut other } = pair()?;
    other.say(&facts(1, 4, 4, 2))?;
    rig.fence(&mut [&mut one, &mut other])?;
    rig.agents.seek(&[1, 2]);
    assert_eq!((one.asked()?, other.asked()?), (sought(&[2]), sought(&[1, 2])));
    unable(&other, 0, "its driver is gone")?;
    rig.fence(&mut [&mut one, &mut other])?;
    rig.agents.seek(&[1, 2]);
    assert_eq!((one.asked()?, other.asked()?), (sought(&[1, 2]), sought(&[1, 2])));
    Ok(())
}

#[test]
fn an_agent_joined_later_hears_no_wish_for_a_model_that_another_serves() -> Tested {
    let (first, desk) = host("first");
    let (second, bench) = host("second");
    second.set(Door { unreachable: Some(WorkerFault::Unreachable("off".to_owned())), ..Door::default() });
    let uses = [used(1), used(2)];
    let rig = rig(vec![desk, bench], uses.to_vec());
    let mut one = rig.connected(&[&first], &uses)?.pop().ok_or("the first")?;
    one.say(&facts(1, 4, 4, 2))?;
    rig.fence(&mut [&mut one])?;
    rig.agents.seek(&[1, 2]);
    assert_eq!(one.asked()?, sought(&[1, 2]));
    second.set(Door::default());
    rig.clock.advance(Duration::from_secs(10));
    rig.agents.seek(&[1, 2]);
    rig.settle();
    let mut later = second.next()?;
    later.assert_joining(&uses)?;
    assert_eq!(later.asked()?, sought(&[2]));
    Ok(())
}

#[test]
fn an_agent_that_unloaded_the_model_holds_it_no_longer_once_it_was_looked_at_again() -> Tested {
    let Pair { rig, mut one, mut other } = pair()?;
    one.say(&facts(1, 4, 4, 2))?;
    rig.fence(&mut [&mut one, &mut other])?;
    rig.agents.seek(&[1]);
    assert_eq!(one.asked()?, sought(&[1]));
    locked(&one.lodged).clear();
    probe_links(&rig.agents);
    for agent in [&mut one, &mut other] {
        assert_eq!(agent.asked()?, EngineAsk::Status);
        agent.say(&AgentTold::State(agent.state()))?;
    }
    rig.fence(&mut [&mut one, &mut other])?;
    rig.agents.seek(&[1]);
    assert_eq!((one.asked()?, other.asked()?), (sought(&[1]), sought(&[1])));
    Ok(())
}

#[test]
fn a_wish_with_no_model_for_an_agent_is_not_sent_to_it() -> Tested {
    let Pair { rig, mut one, mut other } = pair()?;
    other.say(&facts(1, 4, 4, 2))?;
    rig.fence(&mut [&mut one, &mut other])?;
    rig.agents.seek(&[1]);
    assert_eq!(other.asked()?, sought(&[1]));
    rig.agents.begin();
    assert_eq!(one.asked()?, EngineAsk::Works { busy: true });
    Ok(())
}
