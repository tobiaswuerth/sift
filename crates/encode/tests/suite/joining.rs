use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sift_encode::Decoder;
use sift_encode::{
    AgentPlace, AgentSite, FIRST_SHAPE, MOST_AGENTS, MOST_USED, ModelSeam, ModelUsed, Reached, Starting, Wires,
    WorkerFault,
};
use sift_proto::agent::{AgentTold, MachineState};
use sift_proto::asks::EngineAsk;
use sift_proto::worker::VERSION;
use sift_testkit::clock::{Still, Ticking};

use crate::rig::{
    Door, ENGINE, GONE, TOKEN, Tested, alone, asked_crop, clocked, decoder, facts, host, made, rig, used, write,
    written,
};

const UNJOINED: &str = "the agent did not greet: run `sift agent` by hand on its machine to see why";
const OTHER_RELEASE: &str = "the agent that runs the models is of another release of sift: end it on its machine with `sift agent --end`; \
     sift's own agent is started anew by the next call, one that listens is started there by hand";
const NO_AGENT: &str = "no agent runs the models: name one in the settings, or let sift start its own";

fn fault_of_a_call(door: Door) -> Result<WorkerFault, Box<dyn std::error::Error>> {
    let (desk, rig) = alone();
    desk.set(door);
    let model = decoder(&rig.agents, 1);
    Ok(model.write(asked_crop(1)?).err().ok_or("a fault")?)
}

fn said(told: AgentTold) -> Door {
    Door { greeting: vec![told], ..Door::default() }
}

#[test]
fn a_join_sends_the_release_the_token_the_engine_and_each_model_used_in_turn() -> Tested {
    let mut beside = used(2);
    beside.beside = Some(used(3).package);
    let uses = vec![used(1), beside];
    let (desk, site) = host("desk");
    let rig = rig(vec![site], uses.clone());
    rig.agents.seek(&[2, 1]);
    let mut agent = desk.next()?;
    agent.assert_joining(&uses)?;
    assert_eq!(agent.asked()?, EngineAsk::Sought { models: vec![2, 1] });
    Ok(())
}

#[test]
fn each_package_has_one_number_and_an_unknown_one_has_none() {
    let uses = vec![used(1), used(2), used(1)];
    let rig = rig(Vec::new(), uses);
    assert_eq!(rig.agents.model(&used(1).package), Some(1));
    assert_eq!(rig.agents.model(&used(2).package), Some(2));
    assert_eq!(rig.agents.model(&used(9).package), None);
}

#[test]
fn no_more_than_the_most_models_are_numbered_and_told_and_leaving_says_bye() -> Tested {
    let most = u32::try_from(MOST_USED)?;
    let uses: Vec<_> = (1..=most.saturating_add(1)).map(used).collect();
    let (desk, site) = host("desk");
    let rig = rig(vec![site], uses.clone());
    assert_eq!(rig.agents.model(&used(most).package), Some(most));
    assert_eq!(rig.agents.model(&used(most.saturating_add(1)).package), None);
    rig.agents.seek(&[]);
    let mut agent = desk.next()?;
    agent.assert_joining(uses.get(..MOST_USED).ok_or("the first")?)?;
    assert_eq!(agent.asked()?, EngineAsk::Sought { models: Vec::new() });
    drop(rig);
    assert_eq!(agent.hear()?, Some(EngineAsk::Bye));
    assert_eq!(agent.hear()?, None);
    Ok(())
}

#[test]
fn an_agent_of_another_release_is_refused() -> Tested {
    let other = AgentTold::Joined { version: VERSION.saturating_add(1), devices: Vec::new() };
    assert_eq!(fault_of_a_call(said(other))?, WorkerFault::Unreachable(OTHER_RELEASE.to_owned()));
    Ok(())
}

#[test]
fn an_agent_that_refuses_the_join_is_quoted() -> Tested {
    let refused = AgentTold::Refused { call: 0, reason: "the token is wrong".to_owned() };
    assert_eq!(fault_of_a_call(said(refused))?, WorkerFault::Unreachable("the token is wrong".to_owned()));
    let failed = AgentTold::Failed { call: 0, model: 0, reason: "the agent is leaving".to_owned() };
    assert_eq!(fault_of_a_call(said(failed))?, WorkerFault::Unreachable("the agent is leaving".to_owned()));
    Ok(())
}

#[test]
fn an_agent_that_ends_before_it_greets_has_ended_the_connection() -> Tested {
    let door = Door { greeting: Vec::new(), hangs_up: true, ..Door::default() };
    assert_eq!(fault_of_a_call(door)?, WorkerFault::Unreachable(GONE.to_owned()));
    Ok(())
}

#[test]
fn an_agent_that_does_not_greet_within_ten_seconds_is_given_up() -> Tested {
    let (desk, site) = host("desk");
    desk.set(Door { greeting: Vec::new(), ..Door::default() });
    let ticking = Arc::new(Ticking::default());
    ticking.tick(Duration::from_secs(10));
    let kept = clocked(vec![site], vec![used(1)], ticking);
    let model = decoder(&kept.agents, 1);
    let fault = model.write(asked_crop(1)?).err().ok_or("a fault")?;
    assert_eq!(fault, WorkerFault::Unreachable(UNJOINED.to_owned()));
    Ok(())
}

#[test]
fn an_agent_that_takes_nothing_is_told_with_the_cause() -> Tested {
    struct Closed;
    impl io::Write for Closed {
        fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("the door is shut"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let join = || {
        let wires = Wires { to: Box::new(Closed), from: Box::new(io::empty()), hang_up: Box::new(|| {}) };
        Ok(Reached { wires, token: TOKEN.to_owned() })
    };
    let rig =
        rig(vec![AgentSite { name: "desk".to_owned(), place: AgentPlace::Here, join: Box::new(join) }], vec![used(1)]);
    let states = rig.agents.states();
    let state = states.into_iter().next().ok_or("a state")?.state.map_err(|away| away.fault);
    assert_eq!(state, Err(WorkerFault::Ended(format!("{UNJOINED} (the door is shut)"))));
    Ok(())
}

#[test]
fn a_thread_that_cannot_start_ends_the_join_with_its_cause() -> Tested {
    let (desk, site) = host("desk");
    let starting: Starting = Arc::new(|_name, _task| Err(io::Error::other("no more threads")));
    let agents = made(vec![site], vec![used(1)], Arc::new(Still::default()), starting);
    let state = agents.states().into_iter().next().ok_or("a state")?.state.map_err(|away| away.fault);
    let said = "no thread could be started for the agent's answers: no more threads";
    assert_eq!(state, Err(WorkerFault::Ended(said.to_owned())));
    let mut agent = desk.next()?;
    agent.assert_joining(&[])?;
    assert_eq!(agent.hear()?, Some(EngineAsk::Bye));
    assert_eq!(agent.hear()?, None);
    Ok(())
}

#[test]
fn an_agent_that_cannot_be_reached_is_not_tried_again_for_ten_seconds() -> Tested {
    let (desk, rig) = alone();
    let unreachable = WorkerFault::Unreachable("nobody answers at desk.example".to_owned());
    desk.set(Door { unreachable: Some(unreachable.clone()), ..Door::default() });
    let model = decoder(&rig.agents, 1);
    let fault = |asked: &dyn Decoder| -> Result<Option<WorkerFault>, sift_core::wire::Damaged> {
        Ok(asked.write(asked_crop(1)?).err())
    };
    assert_eq!(fault(&model)?, Some(unreachable.clone()));
    rig.clock.advance(Duration::from_millis(9_999));
    assert_eq!(fault(&model)?, Some(unreachable));
    assert_eq!(desk.joins(), 1);
    desk.set(Door::default());
    rig.clock.advance(Duration::from_millis(1));
    assert_eq!(fault(&model)?, None);
    assert_eq!(desk.joins(), 2);
    Ok(())
}

#[test]
fn with_no_agent_named_a_call_is_let_through_and_says_so() -> Tested {
    let rig = rig(Vec::new(), vec![used(1)]);
    let model = decoder(&rig.agents, 1);
    assert_eq!(model.write(asked_crop(1)?).err(), Some(WorkerFault::Unreachable(NO_AGENT.to_owned())));
    assert_eq!(model.standing().shape, FIRST_SHAPE);
    assert!(model.standing().roomy);
    assert_eq!(rig.agents.states().len(), 0);
    Ok(())
}

#[test]
fn no_more_than_the_most_agents_are_kept() {
    let joins = Arc::new(AtomicUsize::new(0));
    let sites = (0..=MOST_AGENTS).map(|number| {
        let counted = Arc::clone(&joins);
        let join = move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Err(WorkerFault::Unreachable(ENGINE.to_owned()))
        };
        AgentSite { name: format!("desk-{number}"), place: AgentPlace::Here, join: Box::new(join) }
    });
    let rig = rig(sites.collect(), vec![used(1)]);
    let names: Vec<String> = rig.agents.states().into_iter().map(|state| state.name).collect();
    assert_eq!(names.len(), MOST_AGENTS);
    assert_eq!(names.last().map(String::as_str), Some("desk-15"));
    assert_eq!(joins.load(Ordering::SeqCst), MOST_AGENTS);
}

#[test]
fn after_the_connection_is_cut_a_later_call_reaches_the_agent_anew() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let first = write(&model, 1)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    assert_eq!(agent.call()?.head.id, 1);
    agent.cut();
    assert_eq!(first.finish(), Err(WorkerFault::Ended(GONE.to_owned())));
    let second = write(&model, 2)?;
    let mut again = desk.next()?;
    again.assert_joining(&[used(1)])?;
    let call = again.call()?;
    again.answer(call.head.id, written("amber"))?;
    assert_eq!(second.finish()?, crate::rig::text("amber"));
    assert_eq!((call.head.id, desk.joins()), (1, 2));
    Ok(())
}

#[test]
fn a_state_is_told_for_each_agent_with_its_name() -> Tested {
    let (desk, rig) = alone();
    let shown = MachineState { devices: Vec::new(), hostings: Vec::new() };
    let states = std::thread::scope(|scope| -> Result<_, Box<dyn std::error::Error>> {
        let asking = scope.spawn(|| rig.agents.states());
        let mut agent = desk.next()?;
        agent.assert_joining(&[used(1)])?;
        assert_eq!(agent.asked()?, EngineAsk::Status);
        agent.say(&AgentTold::State(shown.clone()))?;
        Ok(asking.join().map_err(|_broke| "the asker broke")?)
    })?;
    let told: Vec<_> = states.into_iter().map(|state| (state.name, state.state.map_err(|away| away.fault))).collect();
    assert_eq!(told, [("desk".to_owned(), Ok(shown))]);
    Ok(())
}

#[test]
fn a_state_asked_of_an_agent_that_hangs_up_is_the_fault() -> Tested {
    let (desk, rig) = alone();
    let states = std::thread::scope(|scope| -> Result<_, Box<dyn std::error::Error>> {
        let asking = scope.spawn(|| rig.agents.states());
        let mut agent = desk.next()?;
        agent.assert_joining(&[used(1)])?;
        assert_eq!(agent.asked()?, EngineAsk::Status);
        agent.cut();
        Ok(asking.join().map_err(|_broke| "the asker broke")?)
    })?;
    let told: Vec<_> = states.into_iter().map(|state| state.state.map_err(|away| away.fault)).collect();
    assert_eq!(told, [Err(WorkerFault::Ended(GONE.to_owned()))]);
    Ok(())
}

#[test]
fn the_engine_that_works_tells_it_and_an_agent_joined_later_hears_it_first() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let first = write(&model, 1)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let head = agent.call()?.head;
    agent.answer(head.id, written("basalt"))?;
    first.finish()?;
    rig.agents.begin();
    assert_eq!(agent.asked()?, EngineAsk::Works { busy: true });
    rig.agents.rest(|| true);
    assert_eq!(agent.asked()?, EngineAsk::Works { busy: false });
    rig.agents.begin();
    assert_eq!(agent.asked()?, EngineAsk::Works { busy: true });
    agent.cut();
    sift_testkit::clock::until(|| model.standing().shape == FIRST_SHAPE && desk.joins() == 2);
    let mut again = desk.next()?;
    again.assert_joining(&[used(1)])?;
    assert_eq!(again.asked()?, EngineAsk::Works { busy: true });
    drop(model);
    drop(rig);
    assert_eq!(again.asked()?, EngineAsk::Bye);
    Ok(())
}

#[test]
fn facts_told_for_a_model_that_is_not_used_change_nothing() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let pending = write(&model, 1)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let head = agent.call()?.head;
    agent.say(&facts(7, 100, 100, 4))?;
    agent.answer(head.id, written("cedar"))?;
    pending.finish()?;
    assert_eq!(model.standing().shape, FIRST_SHAPE);
    Ok(())
}

fn joined_after_the_join_was_heard(
    answer: &AgentTold,
    uses: &[ModelUsed],
) -> Result<(Vec<EngineAsk>, Option<WorkerFault>), Box<dyn std::error::Error>> {
    let (desk, site) = host("desk");
    desk.set(Door { greeting: Vec::new(), ..Door::default() });
    let rig = rig(vec![site], uses.to_vec());
    std::thread::scope(|scope| {
        let joining = scope.spawn(|| {
            let states = rig.agents.states();
            drop(rig);
            states.into_iter().next().and_then(|state| state.state.err()).map(|away| away.fault)
        });
        let mut agent = desk.next()?;
        agent.assert_joining(&[])?;
        agent.say(answer)?;
        let mut heard = Vec::new();
        let mut asked = agent.hear()?;
        while let Some(next) = asked {
            let asking = next == EngineAsk::Status;
            heard.push(next);
            if asking {
                agent.cut();
            }
            asked = agent.hear()?;
        }
        Ok((heard, joining.join().map_err(|_broke| "the joiner broke")?))
    })
}

#[test]
fn an_agent_that_greets_then_hears_each_model_in_its_order_with_its_number_from_one() -> Tested {
    let uses = [used(3), used(1), used(2)];
    let greeting = AgentTold::Joined { version: VERSION, devices: Vec::new() };
    let (heard, fault) = joined_after_the_join_was_heard(&greeting, &uses)?;
    let told: Vec<EngineAsk> = (1..)
        .zip(&uses)
        .map(|(model, used)| EngineAsk::Uses { model, package: used.package.clone(), beside: None })
        .chain([EngineAsk::Status])
        .collect();
    assert_eq!(heard, told);
    assert_eq!(fault, Some(WorkerFault::Ended(GONE.to_owned())));
    Ok(())
}

#[test]
fn an_agent_that_refuses_the_join_is_told_in_its_words_and_hears_of_no_model() -> Tested {
    for said in ["the token is not the agent's", "this agent is of another release"] {
        let refusal = AgentTold::Refused { call: 0, reason: said.to_owned() };
        let (heard, fault) = joined_after_the_join_was_heard(&refusal, &[used(1), used(2)])?;
        assert_eq!(heard, []);
        assert_eq!(fault, Some(WorkerFault::Refused(said.to_owned())));
    }
    Ok(())
}

#[test]
fn an_agent_that_greets_with_another_release_is_refused_and_hears_of_no_model() -> Tested {
    let other = AgentTold::Joined { version: VERSION.saturating_add(1), devices: Vec::new() };
    let (heard, fault) = joined_after_the_join_was_heard(&other, &[used(1)])?;
    assert_eq!(heard, [EngineAsk::Bye]);
    assert_eq!(fault, Some(WorkerFault::Refused(OTHER_RELEASE.to_owned())));
    Ok(())
}

#[test]
fn a_model_that_cannot_be_named_after_the_greeting_ends_the_link_with_its_reason() -> Tested {
    let (desk, rig) = alone();
    desk.set(Door { takes: Some(1), ..Door::default() });
    let state = rig.agents.states().into_iter().next().ok_or("a state")?.state.map_err(|away| away.fault);
    assert_eq!(state, Err(WorkerFault::Ended(format!("{GONE} (the agent no longer listens)"))));
    let mut agent = desk.next()?;
    agent.assert_joining(&[])?;
    assert_eq!(agent.hear()?, None);
    Ok(())
}
