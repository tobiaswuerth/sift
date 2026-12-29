use std::sync::mpsc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_encode::{Decoder, Encoder, Urgency, WorkerFault};
use sift_proto::agent::{AgentTold, HostingStands, HostingTold, MachineState};
use sift_proto::asks::EngineAsk;
use sift_proto::calls::AnswerWork;

use crate::calls::worded;
use crate::rig::{
    AgentEnd, Door, GONE, HANG, Host, Rig, Tested, asked_crop, decoder, host, rig, text, used, write, written,
};
use crate::standby::{gated, unable};

const PATIENCE: Duration = Duration::from_secs(4);

pub(crate) type Searched = Result<Vec<Vec<f32>>, WorkerFault>;

pub(crate) struct Joined<const AGENTS: usize> {
    pub(crate) rig: Rig,
    pub(crate) ends: [AgentEnd; AGENTS],
}

pub(crate) fn joined<const AGENTS: usize>(names: [&str; AGENTS]) -> Result<Joined<AGENTS>, Box<dyn std::error::Error>> {
    let (hosts, sites): (Vec<_>, Vec<_>) = names.iter().map(|name| host(name)).unzip();
    let rig = rig(sites, vec![used(1)]);
    let among: Vec<&Host> = hosts.iter().collect();
    let ends = rig.connected(&among, &[used(1)])?.try_into().map_err(|_more| "another count of agents")?;
    Ok(Joined { rig, ends })
}

fn vector() -> AnswerWork {
    AnswerWork::Vectors { width: 3, values: vec![1.0, 0.0, 0.0] }
}

fn assert_asked_nothing_more(rig: &Rig, ends: &mut [AgentEnd]) -> Tested {
    rig.agents.seek(&[1]);
    for end in ends {
        assert_eq!(end.asked()?, EngineAsk::Sought { models: vec![1] });
    }
    Ok(())
}

fn searched(rig: &Rig, agents: impl FnOnce() -> Tested) -> Result<Searched, Box<dyn std::error::Error>> {
    let (_folder, model) = worded(rig)?;
    let pending = model.submit(vec![vec![1]], Urgency::Search)?;
    std::thread::scope(|scope| {
        let finishing = scope.spawn(move || pending.finish());
        agents()?;
        Ok(finishing.join().map_err(|_broke| "the search broke")?)
    })
}

#[test]
fn a_search_an_agent_cannot_run_is_answered_by_the_next_within_the_same_ask() -> Tested {
    let Joined { rig, ends: [mut one, mut other] } = joined(["first", "second"])?;
    let found = searched(&rig, || {
        let call = one.call()?;
        unable(&one, call.head.id, "the card is too small")?;
        let again = other.call()?;
        assert!(again.head.search);
        assert_eq!(again.work, call.work);
        other.answer(again.head.id, vector())
    })?;
    assert_eq!(found, Ok(vec![vec![1.0, 0.0, 0.0]]));
    assert_asked_nothing_more(&rig, &mut [one, other])
}

#[test]
fn a_search_no_agent_can_run_asks_each_once_and_says_why_each_could_not() -> Tested {
    let Joined { rig, mut ends } = joined(["first", "second", "third"])?;
    let found = searched(&rig, || {
        for (end, reason) in ends.iter_mut().zip(["too small", "no form", "no files"]) {
            let id = end.call()?.head.id;
            unable(end, id, reason)?;
        }
        Ok(())
    })?;
    assert_eq!(found, Err(WorkerFault::Unserved("first: too small; second: no form; third: no files".to_owned())));
    assert_asked_nothing_more(&rig, &mut ends)
}

#[test]
fn a_search_whose_link_breaks_or_is_refused_gives_its_own_fault_and_is_not_asked_again() -> Tested {
    let Joined { rig, ends: [mut one, other] } = joined(["first", "second"])?;
    let found = searched(&rig, || {
        let id = one.call()?.head.id;
        one.say(&AgentTold::Refused { call: id, reason: "too long".to_owned() })
    })?;
    assert_eq!(found, Err(WorkerFault::Refused("too long".to_owned())));
    let broken = searched(&rig, || {
        one.call()?;
        one.cut();
        Ok(())
    })?;
    assert_eq!(broken, Err(WorkerFault::Ended(GONE.to_owned())));
    assert_asked_nothing_more(&rig, &mut [other])
}

fn put_off(agent: &AgentEnd, call: u64, reason: &str) -> Tested {
    agent.say(&AgentTold::NotNow { call, reason: reason.to_owned() })
}

#[test]
fn a_search_an_agent_puts_off_is_answered_by_the_next_within_the_same_ask() -> Tested {
    let Joined { rig, ends: [mut one, mut other] } = joined(["first", "second"])?;
    let found = searched(&rig, || {
        let call = one.call()?;
        put_off(&one, call.head.id, "too little memory is free")?;
        let again = other.call()?;
        assert_eq!((again.head.search, again.work), (true, call.work));
        other.answer(again.head.id, vector())
    })?;
    assert_eq!(found, Ok(vec![vec![1.0, 0.0, 0.0]]));
    assert_asked_nothing_more(&rig, &mut [one, other])
}

#[test]
fn a_search_that_one_agent_puts_off_and_no_other_answers_ends_with_the_first_reason() -> Tested {
    type Second = fn(&AgentEnd, u64) -> Tested;
    let seconds: [Second; 3] = [
        |agent, call| put_off(agent, call, "its files are being fetched"),
        |agent, call| unable(agent, call, "the card is too small"),
        |agent, _call| {
            agent.cut();
            Ok(())
        },
    ];
    for second in seconds {
        let Joined { rig, ends: [mut one, mut other] } = joined(["first", "second"])?;
        let found = searched(&rig, || {
            let id = one.call()?.head.id;
            put_off(&one, id, "too little memory is free")?;
            let again = other.call()?.head.id;
            second(&other, again)
        })?;
        assert_eq!(found, Err(WorkerFault::NotNow("first: too little memory is free".to_owned())));
        assert_asked_nothing_more(&rig, &mut [one])?;
    }
    Ok(())
}

#[test]
fn a_search_put_off_while_another_agent_is_joined_for_the_first_time_waits_for_it() -> Tested {
    let (first, desk) = host("first");
    let (second, bench) = host("second");
    let (gate, bench) = gated(bench);
    let rig = rig(vec![desk, bench], vec![used(1)]);
    let mut later = None;
    let found = searched(&rig, || {
        gate.entered.recv_timeout(HANG)?;
        let mut agent = first.next()?;
        agent.assert_joining(&[used(1)])?;
        let id = agent.call()?.head.id;
        put_off(&agent, id, "too little memory is free")?;
        gate.release.send(())?;
        let joined = later.insert(second.next()?);
        joined.assert_joining(&[used(1)])?;
        let again = joined.call()?.head.id;
        joined.answer(again, vector())
    })?;
    assert_eq!(found, Ok(vec![vec![1.0, 0.0, 0.0]]));
    Ok(())
}

#[test]
fn a_search_answered_as_unable_while_another_agent_is_being_joined_waits_for_it() -> Tested {
    let (first, desk) = host("first");
    let (second, bench) = host("second");
    let (gate, bench) = gated(bench);
    let rig = rig(vec![desk, bench], vec![used(1)]);
    let mut later = None;
    let found = searched(&rig, || {
        gate.entered.recv_timeout(HANG)?;
        let mut agent = first.next()?;
        agent.assert_joining(&[used(1)])?;
        let id = agent.call()?.head.id;
        unable(&agent, id, "the card is too small")?;
        gate.release.send(())?;
        let joined = later.insert(second.next()?);
        joined.assert_joining(&[used(1)])?;
        let again = joined.call()?.head.id;
        joined.answer(again, vector())
    })?;
    assert_eq!(found, Ok(vec![vec![1.0, 0.0, 0.0]]));
    Ok(())
}

#[test]
fn a_search_that_waited_for_a_join_that_failed_names_every_reason_however_old_the_first_one_is() -> Tested {
    let (first, desk) = host("first");
    let (second, bench) = host("second");
    second.set(Door { unreachable: Some(WorkerFault::Unserved("off".to_owned())), ..Door::default() });
    let (gate, bench) = gated(bench);
    let rig = rig(vec![desk, bench], vec![used(1)]);
    let found = searched(&rig, || {
        gate.entered.recv_timeout(HANG)?;
        gate.release.send(())?;
        rig.settle();
        let mut agent = first.next()?;
        agent.assert_joining(&[used(1)])?;
        let id = agent.call()?.head.id;
        rig.settle();
        rig.clock.advance(Duration::from_secs(11));
        unable(&agent, id, "the card is too small")?;
        gate.entered.recv_timeout(HANG)?;
        rig.clock.advance(Duration::from_secs(11));
        gate.release.send(())?;
        Ok(())
    })?;
    assert_eq!(found, Err(WorkerFault::Unserved("first: the card is too small; second: off".to_owned())));
    assert_eq!(second.joins(), 2);
    Ok(())
}

#[test]
fn an_agent_that_says_ahead_it_cannot_run_a_model_is_not_asked_and_its_waiting_call_is_left() -> Tested {
    let Joined { rig, ends: [mut one, mut other] } = joined(["first", "second"])?;
    let model = decoder(&rig.agents, 1);
    let waiting = write(&model, 1)?;
    let id = one.call()?.head.id;
    unable(&one, 0, "the files could not be fetched")?;
    one.answer(id, written("amber"))?;
    assert_eq!(waiting.finish()?, text("amber"));
    let next = write(&model, 2)?;
    let answered = other.call()?.head.id;
    other.answer(answered, written("basalt"))?;
    assert_eq!(next.finish()?, text("basalt"));
    Ok(())
}

#[test]
fn with_one_agent_that_said_ahead_it_cannot_a_call_is_never_sent() -> Tested {
    let Joined { rig, ends: [mut desk] } = joined(["desk"])?;
    let model = decoder(&rig.agents, 1);
    unable(&desk, 0, "the files could not be fetched")?;
    rig.fence(&mut [&mut desk])?;
    let said = WorkerFault::Unserved("the files could not be fetched".to_owned());
    assert_eq!(model.write(asked_crop(1)?).err(), Some(said));
    assert_asked_nothing_more(&rig, &mut [desk])
}

#[test]
fn a_status_waits_for_a_join_under_way() -> Tested {
    let (first, desk) = host("desk");
    let (second, bench) = host("bench");
    let (gate, bench) = gated(bench);
    let rig = rig(vec![desk, bench], vec![used(1)]);
    let model = decoder(&rig.agents, 1);
    let pending = write(&model, 1)?;
    gate.entered.recv_timeout(HANG)?;
    let mut agent = first.next()?;
    agent.assert_joining(&[used(1)])?;
    agent.call()?;
    let shown = MachineState { devices: Vec::new(), hostings: Vec::new() };
    let told = std::thread::scope(|scope| -> Result<_, Box<dyn std::error::Error>> {
        let asking = scope.spawn(|| rig.agents.states());
        gate.release.send(())?;
        assert_eq!(agent.asked()?, EngineAsk::Status);
        agent.say(&AgentTold::State(shown.clone()))?;
        let mut later = second.next()?;
        later.assert_joining(&[used(1)])?;
        assert_eq!(later.asked()?, EngineAsk::Status);
        later.say(&AgentTold::State(shown.clone()))?;
        Ok(asking.join().map_err(|_broke| "the asker broke")?)
    })?;
    let states: Vec<_> = told.into_iter().map(|state| state.state.map_err(|away| away.fault)).collect();
    assert_eq!(states, [Ok(shown.clone()), Ok(shown)]);
    drop(pending);
    Ok(())
}

#[test]
fn a_model_whose_files_are_being_fetched_is_told_in_the_state_as_it_is() -> Tested {
    let Joined { rig, ends: [mut desk] } = joined(["desk"])?;
    let fetching = HostingTold {
        package: ContentHash::of(b"a fictional model"),
        card: None,
        stands: HostingStands::Fetching,
        size: 0,
        bytes: 0,
        why: "its files are being fetched to the agent's machine".to_owned(),
    };
    let shown = MachineState { devices: Vec::new(), hostings: vec![fetching] };
    let told = std::thread::scope(|scope| -> Result<_, Box<dyn std::error::Error>> {
        let asking = scope.spawn(|| rig.agents.states());
        assert_eq!(desk.asked()?, EngineAsk::Status);
        desk.say(&AgentTold::State(shown.clone()))?;
        Ok(asking.join().map_err(|_broke| "the asker broke")?)
    })?;
    let states: Vec<_> = told.into_iter().map(|state| state.state.map_err(|away| away.fault)).collect();
    assert_eq!(states, [Ok(shown)]);
    Ok(())
}

fn marked_and_stale() -> Result<Joined<2>, Box<dyn std::error::Error>> {
    let Joined { rig, ends: [mut one, mut other] } = joined(["first", "second"])?;
    unable(&one, 0, "no room")?;
    unable(&other, 0, "no form")?;
    rig.fence(&mut [&mut one, &mut other])?;
    rig.clock.advance(Duration::from_secs(10));
    Ok(Joined { rig, ends: [one, other] })
}

fn both_refused() -> WorkerFault {
    WorkerFault::Unserved("first: the card is too small; second: the form is missing".to_owned())
}

#[test]
fn with_both_marks_older_than_ten_seconds_each_bulk_call_probes_one_agent_before_the_fault() -> Tested {
    let Joined { rig, ends: [mut one, mut other] } = marked_and_stale()?;
    let model = decoder(&rig.agents, 1);
    let first = write(&model, 1)?;
    let call = one.call()?.head.id;
    unable(&one, call, "the card is too small")?;
    assert_eq!(first.finish(), Err(WorkerFault::Crowded));
    let second = write(&model, 2)?;
    let lacking = other.call()?.head.id;
    unable(&other, lacking, "the form is missing")?;
    assert_eq!(second.finish(), Err(both_refused()));
    assert_asked_nothing_more(&rig, &mut [one, other])
}

#[test]
fn with_both_marks_older_than_ten_seconds_a_search_probes_both_agents_in_one_go() -> Tested {
    let Joined { rig, ends: [mut one, mut other] } = marked_and_stale()?;
    let found = searched(&rig, || {
        let call = one.call()?.head.id;
        unable(&one, call, "the card is too small")?;
        let again = other.call()?.head.id;
        unable(&other, again, "the form is missing")
    })?;
    assert_eq!(found, Err(both_refused()));
    assert_asked_nothing_more(&rig, &mut [one, other])
}

#[test]
fn a_search_refused_or_crowded_by_an_agent_with_an_old_mark_ends_with_that_after_one_call() -> Tested {
    for expected in [WorkerFault::Refused("too long".to_owned()), WorkerFault::Crowded] {
        let Joined { rig, ends: [mut desk] } = joined(["desk"])?;
        unable(&desk, 0, "no room")?;
        rig.fence(&mut [&mut desk])?;
        rig.clock.advance(Duration::from_secs(10));
        let found = searched(&rig, || {
            let id = desk.call()?.head.id;
            desk.say(&match expected {
                WorkerFault::Crowded => AgentTold::Crowded { call: id },
                WorkerFault::Refused(_)
                | WorkerFault::Unreachable(_)
                | WorkerFault::Unserved(_)
                | WorkerFault::Ended(_)
                | WorkerFault::NotNow(_)
                | WorkerFault::Lost(_) => AgentTold::Refused { call: id, reason: "too long".to_owned() },
            })
        })?;
        assert_eq!(found, Err(expected));
        assert_asked_nothing_more(&rig, &mut [desk])?;
    }
    Ok(())
}

#[test]
fn agents_that_take_ten_seconds_to_decline_a_search_are_each_asked_once() -> Tested {
    let Joined { rig, ends: [mut one, mut other] } = joined(["first", "second"])?;
    let (_folder, model) = worded(&rig)?;
    let pending = model.submit(vec![vec![1]], Urgency::Search)?;
    let found = std::thread::scope(|scope| -> Result<_, Box<dyn std::error::Error>> {
        let (ended, finished) = mpsc::channel();
        scope.spawn(move || ended.send(pending.finish()));
        for (end, reason) in [(&mut one, "the card is too small"), (&mut other, "the form is missing")] {
            let id = end.call()?.head.id;
            rig.clock.advance(Duration::from_secs(10));
            unable(end, id, reason)?;
        }
        let found = finished.recv_timeout(PATIENCE);
        one.cut();
        other.cut();
        Ok(found)
    })?;
    assert_eq!(found, Ok(Err(both_refused())));
    Ok(())
}
