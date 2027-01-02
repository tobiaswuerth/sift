use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Barrier, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_encode::{AgentSite, Decoder, ModelSeam, Urgency, WorkerFault, states_known};
use sift_proto::agent::{AgentTold, MachineState};
use sift_proto::asks::EngineAsk;

use crate::calls::worded;
use crate::rig::{
    AgentEnd, Door, HANG, Rig, Tested, alone, asked_crop, decoder, facts, host, rig, text, used, write, written,
};

pub(crate) struct Gate {
    pub(crate) entered: Receiver<()>,
    pub(crate) release: Sender<()>,
}

pub(crate) fn gated(site: AgentSite) -> (Gate, AgentSite) {
    let (entering, entered) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let AgentSite { name, place, join } = site;
    let held = Mutex::new(released);
    let waiting = move || {
        let _entering = entering.send(());
        let _released = locked(&held).recv_timeout(HANG);
        join()
    };
    (Gate { entered, release }, AgentSite { name, place, join: Box::new(waiting) })
}

pub(crate) struct Pair {
    pub(crate) rig: Rig,
    pub(crate) one: AgentEnd,
    pub(crate) other: AgentEnd,
}

pub(crate) fn two() -> Result<Pair, Box<dyn std::error::Error>> {
    let (first, desk) = host("first");
    let (second, bench) = host("second");
    let rig = rig(vec![desk, bench], vec![used(1)]);
    let mut ends = rig.connected(&[&first, &second], &[used(1)])?.into_iter();
    let (one, other) = (ends.next().ok_or("the first")?, ends.next().ok_or("the second")?);
    Ok(Pair { rig, one, other })
}

pub(crate) fn unable(agent: &AgentEnd, call: u64, reason: &str) -> Tested {
    agent.say(&AgentTold::Unable { call, model: 1, reason: reason.to_owned() })
}

fn both_unable() -> WorkerFault {
    WorkerFault::Unserved("first: the card is too small; second: the form is missing".to_owned())
}

#[test]
fn a_call_an_agent_cannot_run_is_crowded_and_the_next_ones_go_to_the_other() -> Tested {
    let Pair { rig, mut one, mut other } = two()?;
    let model = decoder(&rig.agents, 1);
    let lost = write(&model, 1)?;
    let call = one.call()?.head.id;
    unable(&one, call, "the card is too small")?;
    assert_eq!(lost.finish(), Err(WorkerFault::Crowded));
    for shade in [2, 3] {
        let passed = write(&model, shade)?;
        let answered = other.call()?.head.id;
        other.answer(answered, written("amber"))?;
        assert_eq!(passed.finish()?, text("amber"));
        rig.clock.advance(Duration::from_secs(10));
    }
    Ok(())
}

#[test]
fn with_both_agents_unable_each_says_why_and_they_are_tried_again_after_ten_seconds() -> Tested {
    let Pair { rig, mut one, mut other } = two()?;
    let model = decoder(&rig.agents, 1);
    let lost = write(&model, 1)?;
    let call = one.call()?.head.id;
    unable(&one, call, "the card is too small")?;
    assert_eq!(lost.finish(), Err(WorkerFault::Crowded));
    let refused = write(&model, 2)?;
    let lacking = other.call()?.head.id;
    unable(&other, lacking, "the form is missing")?;
    assert_eq!(refused.finish(), Err(both_unable()));
    assert_eq!(model.write(asked_crop(3)?).err(), Some(both_unable()));
    assert!(model.standing().roomy);
    let (_folder, encoder) = worded(&rig)?;
    for urgency in [Urgency::Search, Urgency::Bulk] {
        assert_eq!(sift_encode::Encoder::submit(&encoder, vec![vec![1]], urgency).err(), Some(both_unable()));
    }
    rig.clock.advance(Duration::from_millis(9_999));
    assert_eq!(model.write(asked_crop(4)?).err(), Some(both_unable()));
    rig.clock.advance(Duration::from_millis(1));
    let again = write(&model, 4)?;
    one.call()?;
    drop(again);
    Ok(())
}

#[test]
fn an_agent_that_is_gone_leaves_the_marked_one_to_be_tried_after_ten_seconds() -> Tested {
    let (first, desk) = host("first");
    let (second, bench) = host("second");
    let rig = rig(vec![desk, bench], vec![used(1)]);
    let mut ends = rig.connected(&[&first, &second], &[used(1)])?.into_iter();
    let (mut one, other) = (ends.next().ok_or("the first")?, ends.next().ok_or("the second")?);
    let model = decoder(&rig.agents, 1);
    let lost = write(&model, 1)?;
    let call = one.call()?.head.id;
    unable(&one, call, "the card is too small")?;
    assert_eq!(lost.finish(), Err(WorkerFault::Crowded));
    let cut = write(&model, 2)?;
    second.set(Door { unreachable: Some(WorkerFault::Unreachable("off".to_owned())), ..Door::default() });
    other.cut();
    assert_eq!(cut.finish(), Err(WorkerFault::Ended(crate::rig::GONE.to_owned())));
    rig.clock.advance(Duration::from_secs(10));
    assert_eq!(model.write(asked_crop(3)?).err(), Some(WorkerFault::Crowded));
    rig.settle();
    let tried = write(&model, 4)?;
    one.call()?;
    drop(tried);
    Ok(())
}

#[test]
fn with_one_agent_unable_and_one_away_the_fault_names_both_until_the_away_one_is_due() -> Tested {
    let (first, desk) = host("first");
    let (second, bench) = host("second");
    second.set(Door { unreachable: Some(WorkerFault::Unserved("off".to_owned())), ..Door::default() });
    let rig = rig(vec![desk, bench], vec![used(1)]);
    let model = decoder(&rig.agents, 1);
    let pending = write(&model, 1)?;
    rig.settle();
    let mut agent = first.next()?;
    agent.assert_joining(&[used(1)])?;
    let call = agent.call()?.head.id;
    unable(&agent, call, "the card is too small")?;
    let said = WorkerFault::Unserved("first: the card is too small; second: off".to_owned());
    assert_eq!(pending.finish(), Err(said.clone()));
    assert_eq!(model.write(asked_crop(2)?).err(), Some(said));
    second.set(Door::default());
    rig.clock.advance(Duration::from_secs(10));
    assert_eq!(model.write(asked_crop(3)?).err(), Some(WorkerFault::Crowded));
    rig.settle();
    let mut later = second.next()?;
    later.assert_joining(&[used(1)])?;
    let passed = write(&model, 4)?;
    let answered = later.call()?.head.id;
    later.answer(answered, written("cedar"))?;
    assert_eq!(passed.finish()?, text("cedar"));
    Ok(())
}

#[test]
fn an_unable_answer_while_the_other_agent_is_still_being_joined_is_crowded() -> Tested {
    let (first, desk) = host("first");
    let (second, bench) = host("second");
    let (gate, bench) = gated(bench);
    let rig = rig(vec![desk, bench], vec![used(1)]);
    let model = decoder(&rig.agents, 1);
    let pending = write(&model, 1)?;
    gate.entered.recv_timeout(HANG)?;
    let mut agent = first.next()?;
    agent.assert_joining(&[used(1)])?;
    let call = agent.call()?.head.id;
    unable(&agent, call, "the card is too small")?;
    assert_eq!(pending.finish(), Err(WorkerFault::Crowded));
    gate.release.send(())?;
    rig.settle();
    second.next()?.assert_joining(&[used(1)])?;
    Ok(())
}

#[test]
fn facts_of_a_model_an_agent_could_not_load_let_its_calls_through_again() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let mut ends = rig.connected(&[&desk], &[used(1)])?;
    let agent = ends.first_mut().ok_or("an agent")?;
    let lost = write(&model, 1)?;
    let call = agent.call()?.head.id;
    unable(agent, call, "no room")?;
    assert_eq!(lost.finish(), Err(WorkerFault::Unserved("no room".to_owned())));
    agent.say(&facts(1, 4, 4, 2))?;
    rig.fence(&mut [agent])?;
    assert_eq!(model.standing().shape, crate::rig::shaped(4, 4));
    let again = write(&model, 2)?;
    agent.call()?;
    drop(again);
    Ok(())
}

#[test]
fn a_call_the_agent_answers_as_crowded_is_crowded_and_the_link_goes_on() -> Tested {
    let (desk, rig) = alone();
    let model = decoder(&rig.agents, 1);
    let first = write(&model, 1)?;
    let mut agent = desk.next()?;
    agent.assert_joining(&[used(1)])?;
    let call = agent.call()?.head.id;
    agent.say(&AgentTold::Crowded { call })?;
    assert_eq!(first.finish(), Err(WorkerFault::Crowded));
    let second = write(&model, 2)?;
    let answered = agent.call()?.head.id;
    agent.answer(answered, written("basalt"))?;
    assert_eq!(second.finish()?, text("basalt"));
    assert_eq!(desk.joins(), 1);
    Ok(())
}

#[test]
fn a_call_does_not_wait_for_the_join_of_another_agent() -> Tested {
    let (first, one) = host("first");
    let (second, other) = host("second");
    let (gate, other) = gated(other);
    let rig = rig(vec![one, other], vec![used(1)]);
    let model = decoder(&rig.agents, 1);
    let pending = write(&model, 1)?;
    gate.entered.recv_timeout(HANG)?;
    let full = model.write(asked_crop(2)?).err();
    assert_eq!(full, Some(WorkerFault::Crowded));
    assert_eq!(second.joins(), 0);
    gate.release.send(())?;
    rig.settle();
    let mut agent = first.next()?;
    agent.assert_joining(&[used(1)])?;
    agent.call()?;
    let mut later = second.next()?;
    later.assert_joining(&[used(1)])?;
    let next = write(&model, 3)?;
    later.call()?;
    assert_eq!(second.joins(), 1);
    drop((pending, next));
    Ok(())
}

#[test]
fn a_second_caller_waits_for_the_join_under_way_and_no_agent_is_joined_twice() -> Tested {
    let (desk, site) = host("desk");
    let (gate, site) = gated(site);
    let rig = rig(vec![site], vec![used(1)]);
    let states = std::thread::scope(|scope| -> Result<_, Box<dyn std::error::Error>> {
        let first = scope.spawn(|| rig.agents.seek(&[1]));
        gate.entered.recv_timeout(HANG)?;
        let second = scope.spawn(|| rig.agents.seek(&[2]));
        gate.release.send(())?;
        first.join().map_err(|_broke| "the first broke")?;
        second.join().map_err(|_broke| "the second broke")?;
        Ok(())
    });
    states?;
    assert_eq!(desk.joins(), 1);
    Ok(())
}

#[test]
fn a_seat_joined_later_is_told_that_the_engine_works_and_what_was_sought_within_forty_seconds() -> Tested {
    for (later, told) in [(39_999, true), (40_000, false)] {
        let (first, one) = host("first");
        let (second, other) = host("second");
        second.set(Door { unreachable: Some(WorkerFault::Unreachable("off".to_owned())), ..Door::default() });
        let rig = rig(vec![one, other], vec![used(1)]);
        rig.agents.begin();
        rig.agents.seek(&[1]);
        rig.settle();
        let mut agent = first.next()?;
        agent.assert_joining(&[used(1)])?;
        assert_eq!(agent.asked()?, EngineAsk::Works { busy: true });
        assert_eq!(agent.asked()?, EngineAsk::Sought { models: vec![1] });
        second.set(Door::default());
        rig.clock.advance(Duration::from_millis(later));
        let model = decoder(&rig.agents, 1);
        let _standing = model.standing();
        rig.settle();
        let mut joined_later = second.next()?;
        joined_later.assert_joining(&[used(1)])?;
        assert_eq!(joined_later.asked()?, EngineAsk::Works { busy: true });
        if told {
            assert_eq!(joined_later.asked()?, EngineAsk::Sought { models: vec![1] });
        }
        rig.agents.rest(|| true);
        assert_eq!(joined_later.asked()?, EngineAsk::Works { busy: false });
    }
    Ok(())
}

#[test]
fn a_failed_join_is_remembered_for_ten_seconds_from_its_end() -> Tested {
    let (desk, site) = host("desk");
    desk.set(Door { unreachable: Some(WorkerFault::Unreachable("off".to_owned())), ..Door::default() });
    let joining_took = Duration::from_secs(5);
    let clock: Arc<Mutex<Option<Arc<sift_testkit::clock::Still>>>> = Arc::default();
    let AgentSite { name, place, join } = site;
    let ticking = Arc::clone(&clock);
    let slow = move || {
        let first_join = locked(&ticking).take();
        if let Some(started) = first_join {
            started.advance(joining_took);
        }
        join()
    };
    let rig = rig(vec![AgentSite { name, place, join: Box::new(slow) }], vec![used(1)]);
    *locked(&clock) = Some(Arc::clone(&rig.clock));
    let model = decoder(&rig.agents, 1);
    let fault = || -> Result<Option<WorkerFault>, sift_core::wire::Damaged> { Ok(model.write(asked_crop(1)?).err()) };
    fault()?;
    rig.clock.advance(Duration::from_millis(9_999));
    fault()?;
    assert_eq!(desk.joins(), 1);
    rig.clock.advance(Duration::from_millis(1));
    fault()?;
    assert_eq!(desk.joins(), 2);
    Ok(())
}

#[test]
fn two_status_asks_at_once_on_one_link_both_get_a_state() -> Tested {
    let (desk, rig) = alone();
    let mut ends = rig.connected(&[&desk], &[used(1)])?;
    let agent = ends.first_mut().ok_or("an agent")?;
    let shown = MachineState { devices: Vec::new(), hostings: Vec::new() };
    let together = Barrier::new(2);
    let told = std::thread::scope(|scope| -> Result<_, Box<dyn std::error::Error>> {
        let ask = || {
            together.wait();
            rig.agents.states().into_iter().map(|state| state.state).collect::<Vec<_>>()
        };
        let asking = [scope.spawn(ask), scope.spawn(ask)];
        let asked = (agent.asked()?, agent.asked()?);
        agent.say(&AgentTold::State(shown.clone()))?;
        agent.say(&AgentTold::State(shown.clone()))?;
        assert_eq!(asked, (EngineAsk::Status, EngineAsk::Status));
        let mut told = Vec::new();
        for one in asking {
            told.extend(one.join().map_err(|_broke| "an asker broke")?);
        }
        Ok(told)
    })?;
    assert_eq!(told, [Ok(shown.clone()), Ok(shown)]);
    Ok(())
}

#[test]
fn a_state_answers_one_ask_and_not_the_one_made_after_it() -> Tested {
    let (desk, rig) = alone();
    let mut ends = rig.connected(&[&desk], &[used(1)])?;
    let agent = ends.first_mut().ok_or("an agent")?;
    let shown = MachineState { devices: Vec::new(), hostings: Vec::new() };
    let told = std::thread::scope(|scope| -> Result<_, Box<dyn std::error::Error>> {
        let ask = || {
            let states = rig.agents.states().into_iter();
            states.map(|state| state.state.map_err(|away| away.fault)).collect::<Vec<_>>()
        };
        let asking = [scope.spawn(ask), scope.spawn(ask)];
        let asked = (agent.asked()?, agent.asked()?);
        agent.say(&AgentTold::State(shown.clone()))?;
        agent.cut();
        assert_eq!(asked, (EngineAsk::Status, EngineAsk::Status));
        let mut told = Vec::new();
        for one in asking {
            told.extend(one.join().map_err(|_broke| "an asker broke")?);
        }
        Ok(told)
    })?;
    assert_eq!(told.iter().filter(|state| state.is_ok()).count(), 1);
    assert_eq!(told.iter().filter(|state| **state == Err(WorkerFault::Ended(crate::rig::GONE.to_owned()))).count(), 1);
    Ok(())
}

#[test]
fn the_states_that_are_known_leave_out_an_agent_that_is_still_being_joined_and_name_one_that_is_away() -> Tested {
    let (first, one) = host("first");
    let (_second, other) = host("second");
    let (third, off) = host("third");
    let away = WorkerFault::Unreachable("off".to_owned());
    third.set(Door { unreachable: Some(away.clone()), ..Door::default() });
    let (gate, other) = gated(other);
    let rig = rig(vec![off, one, other], vec![used(1)]);
    assert_eq!(states_known(&rig.agents).len(), 0, "no agent was called yet");
    let pending = write(&decoder(&rig.agents, 1), 1)?;
    gate.entered.recv_timeout(HANG)?;
    let mut agent = first.next()?;
    agent.assert_joining(&[used(1)])?;
    agent.call()?;
    let shown = MachineState { devices: Vec::new(), hostings: Vec::new() };
    let told = std::thread::scope(|scope| -> Result<_, Box<dyn std::error::Error>> {
        let asking = scope.spawn(|| states_known(&rig.agents));
        assert_eq!(agent.asked()?, EngineAsk::Status);
        agent.say(&AgentTold::State(shown.clone()))?;
        Ok(asking.join().map_err(|_broke| "the asker broke")?)
    })?;
    let told: Vec<_> = told.into_iter().map(|state| (state.name, state.state.map_err(|gone| gone.fault))).collect();
    assert_eq!(told, [("third".to_owned(), Err(away)), ("first".to_owned(), Ok(shown))]);
    gate.release.send(())?;
    drop(pending);
    Ok(())
}
