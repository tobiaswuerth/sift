use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::{Asker, locked};
use sift_core::time::Clock;
use sift_encode::{AgentPlace, AgentSite, Decoder, ModelSeam, Starting, Urgency, WorkerFault, name_models};
use sift_proto::agent::{AgentTold, MachineState};
use sift_proto::asks::EngineAsk;
use sift_proto::worker::VERSION;
use sift_testkit::clock::Still;
use sift_testkit::latch::Latch;

use crate::hooked::{Hooked, hooked};
use crate::rig::{
    AgentEnd, Clocked, Door, HANG, Host, Rig, SILENCE, SILENT, Tested, asked_crop, clocked, decoder, host,
    joined_within, made, rig, text, used, write, written,
};

const UNSTARTED: &str = "no thread could be started to join the agent: out of threads";
const BEING_JOINED: &str = "the agent is being joined: the next call finds it";
const LEAVING: &str = "this agent is leaving";
const SECOND_LOOK: usize = 3;

pub(crate) struct Watched {
    pub(crate) clock: Arc<Hooked>,
    pub(crate) kept: Clocked,
    desk: Host,
}

pub(crate) fn watched(door: Door) -> Watched {
    let (desk, site) = host("desk");
    desk.set(door);
    let clock = hooked();
    let held: Arc<dyn Clock> = Arc::<Hooked>::clone(&clock);
    let kept = clocked(vec![site], vec![used(1)], held);
    Watched { clock, kept, desk }
}

pub(crate) fn linked(watched: &Watched) -> Result<AgentEnd, Box<dyn std::error::Error>> {
    let _standing = decoder(&watched.kept.agents, 1).standing();
    let mut agent = watched.desk.next()?;
    agent.assert_joining(&[used(1)])?;
    Ok(agent)
}

#[test]
fn a_call_waiting_on_a_link_the_agent_refuses_is_unreachable_with_its_reason() -> Tested {
    let watched = watched(Door::default());
    let mut agent = linked(&watched)?;
    let model = decoder(&watched.kept.agents, 1);
    let pending = write(&model, 1)?;
    agent.call()?;
    agent.say(&AgentTold::Refused { call: 0, reason: LEAVING.to_owned() })?;
    assert_eq!(pending.finish(), Err(WorkerFault::Unserved(LEAVING.to_owned())));
    Ok(())
}

#[test]
fn a_call_asked_on_a_link_the_agent_has_just_refused_is_unreachable_with_its_reason() -> Tested {
    let watched = watched(Door::default());
    let agent = linked(&watched)?;
    let (heard, answered) = mpsc::channel();
    watched.clock.tell_of_answers(heard);
    watched.clock.arm(3, move || {
        let _said = agent.say(&AgentTold::Refused { call: 0, reason: LEAVING.to_owned() });
        let _filed = answered.recv_timeout(HANG);
    });
    let fault = decoder(&watched.kept.agents, 1).write(asked_crop(1)?).err();
    assert_eq!(fault, Some(WorkerFault::Unserved(LEAVING.to_owned())));
    assert_eq!(watched.desk.joins(), 1);
    Ok(())
}

#[test]
fn a_search_goes_on_waiting_for_an_answer_that_is_not_there_when_it_looks() -> Tested {
    let watched = watched(Door::default());
    let mut agent = linked(&watched)?;
    let pending = write(&decoder(&watched.kept.agents, 1), 1)?;
    let id = agent.call()?.head.id;
    watched.clock.arm(SECOND_LOOK, move || drop(agent.answer(id, written("amber"))));
    assert_eq!(pending.timely(Urgency::Search, &Asker::default()), Ok(text("amber")));
    Ok(())
}

#[test]
fn a_greeting_that_comes_while_the_engine_waits_for_it_joins_the_agent() -> Tested {
    let watched = watched(Door { greeting: Vec::new(), ..Door::default() });
    let Watched { clock, kept, desk } = watched;
    let (joined, ends) = mpsc::channel();
    clock.arm(4, move || {
        if let Ok(agent) = desk.next() {
            let _greeted = agent.say(&AgentTold::Joined { version: VERSION, devices: Vec::new() });
            drop(joined.send(agent));
        }
    });
    let model = decoder(&kept.agents, 1);
    let pending = write(&model, 1)?;
    let mut agent = ends.recv_timeout(HANG)?;
    agent.assert_joining(&[used(1)])?;
    let call = agent.call()?.head.id;
    agent.answer(call, written("amber"))?;
    assert_eq!(pending.finish()?, text("amber"));
    Ok(())
}

#[test]
fn a_state_that_does_not_come_within_ten_seconds_of_silence_ends_the_link() -> Tested {
    let watched = watched(Door::default());
    let mut agent = linked(&watched)?;
    let clock = Arc::clone(&watched.clock);
    watched.clock.arm(3, move || clock.still.advance(SILENCE));
    let told: Vec<_> =
        watched.kept.agents.states().into_iter().map(|state| state.state.map_err(|away| away.fault)).collect();
    assert_eq!(told, [Err::<MachineState, _>(WorkerFault::Ended(SILENT.to_owned()))]);
    assert_eq!(agent.asked()?, EngineAsk::Status);
    Ok(())
}

struct HeldJoin {
    site: AgentSite,
    joining: Receiver<()>,
    gate: Arc<Latch>,
}

fn held_join(site: AgentSite) -> HeldJoin {
    let AgentSite { name, place, join } = site;
    let (entered, joining) = mpsc::channel();
    let gate = Arc::new(Latch::default());
    let shut = Arc::clone(&gate);
    let slow = move || {
        let _entered = entered.send(());
        shut.closed_after(HANG);
        join()
    };
    HeldJoin { site: AgentSite { name, place, join: Box::new(slow) }, joining, gate }
}

#[test]
fn a_join_still_under_way_when_the_wait_ends_is_told_and_the_call_after_it_finds_the_agent() -> Tested {
    let (desk, site) = host("desk");
    let HeldJoin { site: slow, joining, gate } = held_join(site);
    let rig = joined_within(Duration::from_millis(1), vec![slow], vec![used(1)]);
    let (model, crop) = (decoder(&rig.agents, 1), asked_crop(1)?);
    std::thread::scope(|scope| -> Tested {
        let first = scope.spawn(|| model.write(crop));
        joining.recv_timeout(HANG)?;
        let told: Vec<_> =
            rig.agents.states().into_iter().map(|state| (state.name, state.state.map_err(|away| away.fault))).collect();
        let away = WorkerFault::Unreachable(BEING_JOINED.to_owned());
        assert_eq!(told, [("desk".to_owned(), Err(away))]);
        gate.release();
        let mut agent = desk.next()?;
        agent.assert_joining(&[used(1)])?;
        let call = agent.call()?.head.id;
        rig.fence(&mut [&mut agent])?;
        agent.answer(call, written("cedar"))?;
        let pending = first.join().map_err(|_broke| "the caller broke")??;
        assert_eq!(pending.finish()?, text("cedar"));
        Ok(())
    })?;
    assert_eq!(desk.joins(), 1);
    Ok(())
}

struct SharedJoin {
    desk: Host,
    rig: Rig,
    joining: Receiver<()>,
}

fn join_ended_by_the_second_caller(door: Door) -> SharedJoin {
    let (desk, site) = host("desk");
    desk.set(door);
    let HeldJoin { site: slow, joining, gate } = held_join(site);
    let tries = AtomicUsize::new(0);
    let failing = move || {
        if tries.fetch_add(1, Ordering::SeqCst) == 1 {
            gate.release();
        }
        Err(off())
    };
    let gone = AgentSite { name: "gone".to_owned(), place: AgentPlace::Here, join: Box::new(failing) };
    SharedJoin { desk, rig: rig(vec![gone, slow], vec![used(1)]), joining }
}

fn off() -> WorkerFault {
    WorkerFault::Unreachable("off".to_owned())
}

fn assert_both_callers_told(shared: &SharedJoin, expected: &Result<MachineState, WorkerFault>) -> Tested {
    let SharedJoin { desk, rig, joining } = shared;
    let state_of = |state: sift_encode::AgentState| state.state.map_err(|away| away.fault);
    let states = || rig.agents.states().into_iter().map(state_of).collect::<Vec<_>>();
    std::thread::scope(|scope| -> Tested {
        let first = scope.spawn(states);
        joining.recv_timeout(HANG)?;
        rig.clock.advance(SILENCE);
        let second = scope.spawn(states);
        if let Ok(shown) = expected {
            let mut agent = desk.next()?;
            agent.assert_joining(&[used(1)])?;
            for _ in 0..2 {
                assert_eq!(agent.asked()?, EngineAsk::Status);
                agent.say(&AgentTold::State(shown.clone()))?;
            }
        }
        for asking in [first, second] {
            let told = asking.join().map_err(|_broke| "the asker broke")?;
            assert_eq!(told, [Err(off()), expected.clone()]);
        }
        Ok(())
    })?;
    assert_eq!(desk.joins(), 1);
    Ok(())
}

#[test]
fn a_caller_that_waits_for_the_join_of_another_is_given_the_agent_or_the_fault_of_that_join() -> Tested {
    let shown = MachineState { devices: Vec::new(), hostings: Vec::new() };
    assert_both_callers_told(&join_ended_by_the_second_caller(Door::default()), &Ok(shown))?;
    let shut = WorkerFault::Unreachable("the door is shut".to_owned());
    let door = Door { unreachable: Some(shut.clone()), ..Door::default() };
    assert_both_callers_told(&join_ended_by_the_second_caller(door), &Err(shut))
}

#[test]
fn a_join_that_gets_no_thread_is_a_failed_join_with_its_reason() -> Tested {
    let (first, one) = host("first");
    let (second, other) = host("second");
    let answers = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&answers);
    let starting: Starting = Arc::new(move |name, task| {
        if name == "sift-agent-join" {
            return Err(io::Error::other("out of threads"));
        }
        let thread = std::thread::Builder::new().name(name).spawn(task)?;
        locked(&kept).push(thread);
        Ok(())
    });
    let agents = made(vec![one, other], vec![used(1)], Arc::new(Still::default()), starting);
    let _standing = decoder(&agents, 1).standing();
    let mut agent = first.next()?;
    agent.assert_joining(&[used(1)])?;
    let shown = MachineState { devices: Vec::new(), hostings: Vec::new() };
    let told = std::thread::scope(|scope| -> Result<_, Box<dyn std::error::Error>> {
        let asking = scope.spawn(|| agents.states());
        assert_eq!(agent.asked()?, EngineAsk::Status);
        agent.say(&AgentTold::State(shown.clone()))?;
        Ok(asking.join().map_err(|_broke| "the asker broke")?)
    })?;
    let states: Vec<_> = told.into_iter().map(|state| state.state.map_err(|away| away.fault)).collect();
    assert_eq!(states, [Ok(shown), Err(WorkerFault::Ended(UNSTARTED.to_owned()))]);
    assert_eq!(second.joins(), 0);
    Ok(())
}

#[test]
fn a_joined_agent_hears_of_each_model_again_and_no_agent_is_dialled_for_it() -> Tested {
    let (first, one) = host("first");
    let (second, other) = host("second");
    second.set(Door { unreachable: Some(WorkerFault::Unreachable("off".to_owned())), ..Door::default() });
    let mut accompanied = used(2);
    accompanied.beside = Some(used(3).package);
    let uses = [used(1), accompanied];
    let rig = rig(vec![one, other], uses.to_vec());
    name_models(&rig.agents);
    assert_eq!((first.joins(), second.joins()), (0, 0));
    let _standing = decoder(&rig.agents, 1).standing();
    rig.settle();
    let mut agent = first.next()?;
    agent.assert_joining(&uses)?;
    second.set(Door::default());
    rig.clock.advance(SILENCE);
    name_models(&rig.agents);
    for (model, used) in (1..).zip(&uses) {
        let (package, beside) = (used.package.clone(), used.beside.clone());
        assert_eq!(agent.asked()?, EngineAsk::Uses { model, package, beside });
    }
    assert_eq!(second.joins(), 1);
    drop(rig);
    assert_eq!(agent.asked()?, EngineAsk::Bye);
    Ok(())
}
