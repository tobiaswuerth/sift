use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_engine::engine::{Engine, Options};
use sift_engine::reply::ModelStatus;
use sift_proto::agent::MachineState;

use crate::meaning::meant;
use crate::rig::{NO_OWN_AGENT, Rig, Tested, Unplugged, options, status};
use crate::toldagent::{ToldAgent, awaiting_room};
use crate::twin::{FAR_WHY, OWN_WHY, package_of, silent, telling_out, unable_own};

pub(crate) fn unanswering(address: &str, fault: &str) -> String {
    format!("the agent at {address} does not answer and is tried again 10 s after each try: {fault}")
}

fn assert_told_with_a_silent_named(own: Option<&ToldAgent>, expected: fn(&str, &str) -> ModelStatus) -> Tested {
    let rig = Rig::new()?;
    rig.model()?;
    let (address, accepted) = silent()?;
    rig.serve(&format!("tok@{address}"))?;
    let mut chosen = options(&rig);
    if let Some(own) = own {
        chosen.agent = own.own();
    }
    let engine = Engine::open(rig.home, chosen, Arc::new(Unplugged))?;
    let seen = status(&engine)?;
    let fault = seen.agents.get(1).and_then(|agent| agent.fault.clone()).ok_or("the named agent did not answer")?;
    assert_eq!(seen.model, expected(&address, &fault));
    assert_eq!(accepted.join().ok(), Some(()));
    Ok(())
}

#[test]
fn a_silent_named_agent_is_named_for_a_model_that_the_own_one_lists_nothing_for() -> Tested {
    assert_told_with_a_silent_named(Some(&ToldAgent::default()), |address, fault| {
        ModelStatus::Unanswered(unanswering(address, fault))
    })
}

#[test]
fn two_agents_that_do_not_answer_are_both_named_with_their_reasons() -> Tested {
    assert_told_with_a_silent_named(None, |address, fault| {
        ModelStatus::Unanswered(format!("{}; this machine: {NO_OWN_AGENT}", unanswering(address, fault)))
    })
}

#[test]
fn a_model_that_one_agent_failed_and_the_other_did_not_answer_for_is_unanswered_with_both() -> Tested {
    let kit = meant()?;
    let own = unable_own(package_of(&kit.rig)?);
    let (address, accepted) = silent()?;
    kit.rig.serve(&format!("tok@{address}"))?;
    let chosen = Options { agent: own.own(), ..options(&kit.rig) };
    let engine = Engine::open(kit.rig.home, chosen, Arc::new(Unplugged))?;
    let seen = status(&engine)?;
    let fault = seen.agents.get(1).and_then(|agent| agent.fault.clone()).ok_or("the named agent did not answer")?;
    let both = format!("{}; this machine: {OWN_WHY}", unanswering(&address, &fault));
    assert_eq!(seen.model, ModelStatus::Unanswered(both));
    assert_eq!(accepted.join().ok(), Some(()));
    Ok(())
}

type Told = fn(ContentHash, &str) -> MachineState;

fn status_with_the_other_telling(told: Told) -> Result<(String, ModelStatus), Box<dyn std::error::Error>> {
    let kit = meant()?;
    let far = ToldAgent::default();
    far.tell(told(package_of(&kit.rig)?, FAR_WHY));
    let address = far.listening()?;
    kit.rig.serve(&format!("tok@{address}"))?;
    let chosen = options(&kit.rig);
    let engine = Engine::open(kit.rig.home, chosen, Arc::new(Unplugged))?;
    Ok((address, status(&engine)?.model))
}

#[test]
fn a_model_that_waits_for_room_at_the_other_agent_is_told_so_under_that_agents_name() -> Tested {
    let (address, told) = status_with_the_other_telling(awaiting_room)?;
    assert_eq!(told, ModelStatus::Waiting(format!("{address}: {FAR_WHY}")));
    Ok(())
}

#[test]
fn a_model_that_the_own_agent_did_not_answer_for_and_the_other_failed_is_unanswered_with_both() -> Tested {
    let (address, told) = status_with_the_other_telling(telling_out)?;
    assert_eq!(told, ModelStatus::Unanswered(format!("this machine: {NO_OWN_AGENT}; {address}: {FAR_WHY}")));
    Ok(())
}
