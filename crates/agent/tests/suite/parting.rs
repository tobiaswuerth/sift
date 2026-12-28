use std::io;

use sift_agent::greeting::Vicinity;
use sift_proto::agent::{AgentHeld, CloseAnswer, HostingStands};
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::stream::receive;
use sift_proto::worker::{ModelKind, WorkerOrder};

use crate::piped::{ON_THE_WAY, Program, Served, Settled, TOKEN, package_used, served};
use crate::rig::{Lane, call, loaded, package, rows};
use crate::shell::{answered_state, joined_engine};

fn closed_from(served: &Served, caller: Vicinity) -> Result<AgentHeld, Box<dyn std::error::Error>> {
    let mut ender = served.connect_from(Settled::Ready, caller)?;
    ender.ask(&EngineAsk::Close { token: TOKEN.to_owned() });
    let answer = receive::<CloseAnswer>(&mut ender.told)?.ok_or("the agent hung up without a word")?;
    if let CloseAnswer::Held(held) = answer { Ok(held) } else { Err(format!("{answer:?} is no holding").into()) }
}

#[test]
fn an_agent_without_engines_answers_a_close_that_it_holds_nothing_and_ends() -> Result<(), Box<dyn std::error::Error>> {
    let mut served = served(Program::There);
    let held = closed_from(&served, Vicinity::Far)?;
    assert_eq!((held.state.hostings, held.engines, held.calls), (Vec::new(), 0, 0));
    served.assert_returned();
    Ok(())
}

#[test]
fn a_close_is_answered_with_the_models_the_engines_and_the_calls_in_hand_and_waiting_but_not_the_withdrawn()
-> Result<(), Box<dyn std::error::Error>> {
    let mut served = served(Program::There);
    let mut engine = joined_engine(&served)?;
    engine.ask(&EngineAsk::Uses { model: 7, package: package_used(), beside: None });
    engine.ask(&call(100, 7, Lane::Bulk, rows()));
    let mut worker = served.peers.recv().map_err(io::Error::other)?;
    worker.say(&loaded(1, &package(1, ModelKind::Embedding)));
    let called = std::iter::from_fn(|| worker.order()).any(|order| matches!(order, WorkerOrder::Call(_)));
    assert!(called, "the first call reaches the model");
    for id in 101..104 {
        engine.ask(&call(id, 7, Lane::Bulk, rows()));
    }
    for id in [100, 103] {
        engine.ask(&EngineAsk::Withdraw { id });
    }
    answered_state(&mut engine);
    let _other = joined_engine(&served)?;
    let held = closed_from(&served, Vicinity::Near)?;
    let hosted: Vec<_> = held.state.hostings.iter().map(|one| (one.package, one.stands)).collect();
    assert_eq!(hosted, [(package_used().hash, HostingStands::In)]);
    assert_eq!((held.engines, held.calls), (2, 2));
    drop(worker);
    served.assert_returned();
    Ok(())
}

#[test]
fn a_close_is_answered_with_the_model_whose_files_are_still_being_fetched() -> Result<(), Box<dyn std::error::Error>> {
    let mut served = served(Program::There);
    let mut engine = joined_engine(&served)?;
    let coming = PackageAt { folder: ON_THE_WAY.to_owned(), ..package_used() };
    engine.ask(&EngineAsk::Uses { model: 7, package: coming, beside: None });
    answered_state(&mut engine);
    let held = closed_from(&served, Vicinity::Near)?;
    let hosted: Vec<_> = held.state.hostings.iter().map(|one| (one.package, one.stands)).collect();
    assert_eq!(hosted, [(package_used().hash, HostingStands::Fetching)]);
    served.assert_returned();
    Ok(())
}
