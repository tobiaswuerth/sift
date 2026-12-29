use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sift_encode::{
    Absence, Decoder, Encoder, LinkLost, ModelSeam, Starting, Urgency, WorkerFault, absence_told, awaited_for, rejoin,
};
use sift_proto::agent::AgentTold;
use sift_testkit::clock::Still;

use crate::calls::worded;
use crate::rig::{
    AgentEnd, Door, GONE, HANG, Host, Rig, SILENCE, Tested, asked_crop, decoder, facts, far_host, host, joined_within,
    made, rig, text, used, write, written,
};
use crate::standby::{gated, unable};

const FAR: &str = "far.example:7";
const TOO_SMALL: &str = "the card is too small";
const NOBODY: &str = "nobody listens";

fn off() -> WorkerFault {
    WorkerFault::Unreachable(NOBODY.to_owned())
}

fn shut(fault: WorkerFault) -> Door {
    Door { unreachable: Some(fault), ..Door::default() }
}

fn silent_far(more: &str) -> String {
    format!("the agent at {FAR} does not answer and is tried again 10 s after each try: {NOBODY}; {more}")
}

fn waited_for(rig: &Rig) -> Option<String> {
    awaited_for(&rig.agents, &used(1).package)
}

struct Beside {
    rig: Rig,
    own: AgentEnd,
    far: Host,
}

fn beside(door: Door) -> Result<Beside, Box<dyn std::error::Error>> {
    let (desk, here) = host("desk");
    let (far, there) = far_host(FAR);
    far.set(door);
    let rig = rig(vec![here, there], vec![used(1)]);
    let mut own = rig.connected(&[&desk], &[used(1)])?.pop().ok_or("the own agent")?;
    unable(&own, 0, TOO_SMALL)?;
    rig.fence(&mut [&mut own])?;
    Ok(Beside { rig, own, far })
}

fn alone_afar() -> (Host, Rig) {
    let (far, site) = far_host(FAR);
    (far, rig(vec![site], vec![used(1)]))
}

fn lost(link: u64) -> WorkerFault {
    WorkerFault::Lost(LinkLost { agent: FAR.to_owned(), link })
}

#[test]
fn a_bulk_call_waits_for_an_agent_elsewhere_that_is_gone_and_is_asked_of_it_once_it_is_back() -> Tested {
    let Beside { rig, mut own, far } = beside(shut(off()))?;
    let model = decoder(&rig.agents, 1);
    let sentence = silent_far(&format!("desk: {TOO_SMALL}"));
    for tries in 1..=3 {
        assert_eq!(model.write(asked_crop(1)?).err(), Some(WorkerFault::NotNow(sentence.clone())));
        assert!(!model.standing().roomy);
        assert_eq!(far.joins(), tries);
        assert_eq!(waited_for(&rig), Some(sentence.clone()));
        rig.clock.advance(SILENCE);
        let _standing = model.standing();
        assert_eq!(waited_for(&rig), Some(sentence.clone()));
        rig.settle();
        unable(&own, 0, TOO_SMALL)?;
        rig.fence(&mut [&mut own])?;
    }
    far.set(Door::default());
    rig.clock.advance(SILENCE);
    let _standing = model.standing();
    rig.settle();
    let mut back = far.next()?;
    back.assert_joining(&[used(1)])?;
    assert_eq!(waited_for(&rig), None);
    let passed = write(&model, 2)?;
    let id = back.call()?.head.id;
    back.answer(id, written("amber"))?;
    assert_eq!(passed.finish()?, text("amber"));
    Ok(())
}

#[test]
fn an_old_mark_of_the_own_agent_is_asked_again_while_the_agent_elsewhere_is_gone() -> Tested {
    let Beside { rig, mut own, far: _far } = beside(shut(off()))?;
    let model = decoder(&rig.agents, 1);
    let (_folder, encoder) = worded(&rig)?;
    let sentence = silent_far(&format!("desk: {TOO_SMALL}"));
    rig.clock.advance(SILENCE);
    let probing = write(&model, 1)?;
    let id = own.call()?.head.id;
    unable(&own, id, TOO_SMALL)?;
    assert_eq!(probing.finish(), Err(WorkerFault::NotNow(sentence.clone())));
    rig.clock.advance(SILENCE);
    let searching = encoder.submit(vec![vec![1]], Urgency::Search)?;
    let asked = own.call()?.head;
    assert!(asked.search);
    unable(&own, asked.id, TOO_SMALL)?;
    assert_eq!(searching.finish(), Err(WorkerFault::NotNow(sentence)));
    Ok(())
}

#[test]
fn with_no_agent_joined_calls_wait_for_the_one_elsewhere_and_a_search_names_it_at_once() -> Tested {
    let (desk, here) = host("desk");
    let (far, there) = far_host(FAR);
    desk.set(shut(WorkerFault::Unreachable("it could not be started".to_owned())));
    far.set(shut(off()));
    let rig = rig(vec![here, there], vec![used(1)]);
    let model = decoder(&rig.agents, 1);
    let said = silent_far("desk: it could not be started");
    assert_eq!(waited_for(&rig), None);
    assert_eq!(model.write(asked_crop(1)?).err(), Some(WorkerFault::NotNow(said.clone())));
    assert!(!model.standing().roomy);
    assert_eq!(waited_for(&rig), Some(said.clone()));
    assert_eq!(awaited_for(&rig.agents, &used(2).package), None);
    let (_folder, encoder) = worded(&rig)?;
    assert_eq!(encoder.submit(vec![vec![1]], Urgency::Search).err(), Some(WorkerFault::NotNow(said)));
    Ok(())
}

#[test]
fn an_agent_elsewhere_that_refuses_the_join_is_told_with_its_reason_and_no_call_waits_for_it() -> Tested {
    let wrong = "the token is wrong";
    let Beside { rig, own: _own, far: _far } = beside(shut(WorkerFault::Refused(wrong.to_owned())))?;
    let model = decoder(&rig.agents, 1);
    let both = WorkerFault::Unreachable(format!("desk: {TOO_SMALL}; {FAR}: {wrong}"));
    assert_eq!(model.write(asked_crop(1)?).err(), Some(both.clone()));
    assert!(model.standing().roomy);
    let (_folder, encoder) = worded(&rig)?;
    assert_eq!(encoder.submit(vec![vec![1]], Urgency::Search).err(), Some(both));
    assert_eq!(waited_for(&rig), None);
    Ok(())
}

#[test]
fn a_search_does_not_wait_for_the_join_of_an_agent_elsewhere_that_is_known_to_be_gone() -> Tested {
    let (desk, here) = host("desk");
    let (far, there) = far_host(FAR);
    far.set(shut(off()));
    let (gate, there) = gated(there);
    let rig = rig(vec![here, there], vec![used(1)]);
    let model = decoder(&rig.agents, 1);
    let _standing = model.standing();
    gate.entered.recv_timeout(HANG)?;
    assert_eq!(waited_for(&rig), None);
    gate.release.send(())?;
    rig.settle();
    let mut own = desk.next()?;
    own.assert_joining(&[used(1)])?;
    rig.clock.advance(SILENCE);
    let _due = model.standing();
    gate.entered.recv_timeout(HANG)?;
    let (_folder, encoder) = worded(&rig)?;
    let searching = encoder.submit(vec![vec![1]], Urgency::Search)?;
    let id = own.call()?.head.id;
    unable(&own, id, TOO_SMALL)?;
    let said = silent_far(&format!("desk: {TOO_SMALL}"));
    assert_eq!(searching.finish(), Err(WorkerFault::NotNow(said)));
    assert_eq!(far.joins(), 1);
    gate.release.send(())?;
    rig.settle();
    assert_eq!(far.joins(), 2);
    Ok(())
}

#[test]
fn a_call_lost_with_an_agent_elsewhere_names_it_and_the_link_whatever_the_age_of_that_link() -> Tested {
    for stood in [SILENCE, Duration::ZERO] {
        let (far, rig) = alone_afar();
        let there = rig.connected(&[&far], &[used(1)])?.pop().ok_or("the agent")?;
        rig.clock.advance(stood);
        let model = decoder(&rig.agents, 1);
        let pending = write(&model, 1)?;
        there.cut();
        assert_eq!(pending.finish(), Err(lost(1)));
    }
    Ok(())
}

#[test]
fn a_call_that_cannot_be_sent_to_an_agent_elsewhere_is_put_off_and_only_the_one_it_held_is_lost() -> Tested {
    for urgency in [Urgency::Bulk, Urgency::Search] {
        let (far, rig) = alone_afar();
        let mut there = rig.connected(&[&far], &[used(1)])?.pop().ok_or("the agent")?;
        there.say(&facts(1, 64, 4, 4))?;
        rig.fence(&mut [&mut there])?;
        let (_folder, encoder) = worded(&rig)?;
        let held = write(&decoder(&rig.agents, 1), 1)?;
        there.call()?;
        there.deafen();
        far.set(shut(off()));
        let fault = encoder.submit(vec![vec![1]], urgency).err().ok_or("a fault")?;
        let cause = WorkerFault::Ended(format!("{GONE} (the agent no longer listens)"));
        assert_eq!(matches!(fault, WorkerFault::NotNow(_)), urgency == Urgency::Bulk, "{fault}");
        assert_eq!(fault == cause, urgency == Urgency::Search, "{fault}");
        assert_eq!(held.finish(), Err(lost(1)));
    }
    Ok(())
}

#[test]
fn a_call_that_fails_on_a_living_link_to_an_agent_elsewhere_keeps_its_own_fault() -> Tested {
    let (far, rig) = alone_afar();
    let mut there = rig.connected(&[&far], &[used(1)])?.pop().ok_or("the agent")?;
    let pending = write(&decoder(&rig.agents, 1), 1)?;
    let call = there.call()?.head.id;
    there.say(&AgentTold::Failed { call, model: 1, reason: "the worker ended".to_owned() })?;
    assert_eq!(pending.finish(), Err(WorkerFault::Ended("the worker ended".to_owned())));
    Ok(())
}

#[test]
fn each_link_lost_is_told_apart_from_the_one_before_it() -> Tested {
    let (far, rig) = alone_afar();
    let model = decoder(&rig.agents, 1);
    for number in 1..=3 {
        let _standing = model.standing();
        rig.settle();
        let mut there = far.next()?;
        there.assert_joining(&[used(1)])?;
        let pending = write(&model, 1)?;
        there.call()?;
        there.cut();
        assert_eq!(pending.finish(), Err(lost(number)));
    }
    Ok(())
}

fn hindered(starting: Starting) -> Result<(WorkerFault, Option<Absence>), Box<dyn std::error::Error>> {
    let (_far, site) = far_host(FAR);
    let agents = made(vec![site], vec![used(1)], Arc::new(Still::default()), starting);
    let state = agents.states().into_iter().next().ok_or("a state")?;
    let waited = WorkerFault::NotNow(awaited_for(&agents, &used(1).package).ok_or("what is waited for")?);
    assert_eq!(decoder(&agents, 1).write(asked_crop(1)?).err(), Some(waited));
    Ok((state.state.err().ok_or("a fault")?, state.absence))
}

#[test]
fn a_fault_of_this_machine_on_the_way_to_an_agent_elsewhere_is_told_as_this_machines() -> Tested {
    let (fault, absence) = hindered(Arc::new(|_name, _task| Err(io::Error::other("no more threads"))))?;
    assert_eq!(fault.to_string(), "no thread could be started for the agent's answers: no more threads");
    let told = absence_told(FAR, &fault, absence.ok_or("an absence")?);
    let said = format!(
        "this machine could not reach out to the agent at {FAR} and tries again 10 s after each try: no thread could be \
         started for the agent's answers: no more threads"
    );
    assert_eq!((absence, told), (Some(Absence::Hindered), Some(said)));
    Ok(())
}

#[test]
fn a_join_that_gets_no_thread_or_breaks_off_is_no_silence_of_the_agent_elsewhere() -> Tested {
    let (desk, here) = host("desk");
    let (_far, there) = far_host(FAR);
    let threads = AtomicUsize::new(0);
    let starting: Starting = Arc::new(move |name, task| {
        if name == "sift-agent-join" {
            return Err(io::Error::other("out of threads"));
        }
        threads.fetch_add(1, Ordering::SeqCst);
        std::thread::Builder::new().name(name).spawn(task).map(drop)
    });
    let agents = made(vec![here, there], vec![used(1)], Arc::new(Still::default()), starting);
    let _standing = decoder(&agents, 1).standing();
    let own = desk.next()?;
    unable(&own, 0, TOO_SMALL)?;
    sift_testkit::clock::until(|| awaited_for(&agents, &used(1).package).is_some());
    let said = awaited_for(&agents, &used(1).package).ok_or("what is waited for")?;
    let begins =
        format!("this machine could not reach out to the agent at {FAR} and tries again 10 s after each try: no");
    assert!(said.starts_with(&begins) && said.ends_with(&format!("; desk: {TOO_SMALL}")), "{said}");
    Ok(())
}

#[test]
fn an_agent_elsewhere_that_went_is_joined_again_without_a_call_and_the_own_one_is_not() -> Tested {
    let (desk, here) = host("desk");
    let (far, there) = far_host(FAR);
    let rig = rig(vec![here, there], vec![used(1)]);
    rejoin(&rig.agents);
    assert_eq!((desk.joins(), far.joins()), (0, 0));
    let ends = rig.connected(&[&desk, &far], &[used(1)])?;
    rejoin(&rig.agents);
    assert_eq!((desk.joins(), far.joins()), (1, 1));
    ends.iter().for_each(AgentEnd::cut);
    far.set(shut(off()));
    sift_testkit::clock::until(|| {
        rejoin(&rig.agents);
        far.joins() == 2
    });
    rig.settle();
    rejoin(&rig.agents);
    assert_eq!(far.joins(), 2);
    rig.clock.advance(SILENCE);
    rejoin(&rig.agents);
    rig.settle();
    assert_eq!((desk.joins(), far.joins()), (1, 3));
    Ok(())
}

#[test]
fn a_bulk_call_that_waited_in_vain_for_a_join_under_way_is_put_off_and_says_so() -> Tested {
    let (desk, here) = host("desk");
    let (gate, here) = gated(here);
    let rig = joined_within(Duration::from_millis(10), vec![here], vec![used(1)]);
    let model = decoder(&rig.agents, 1);
    let put_off = std::thread::scope(|scope| {
        let joining = scope.spawn(|| decoder(&rig.agents, 1).standing().roomy);
        gate.entered.recv_timeout(HANG)?;
        let put_off = model.write(asked_crop(1)?).err();
        gate.release.send(())?;
        assert_eq!(joining.join().ok(), Some(true));
        Ok::<_, Box<dyn std::error::Error>>(put_off)
    })?;
    let joining = "the agent is being joined: the next call finds it".to_owned();
    assert_eq!(put_off, Some(WorkerFault::NotNow(joining)));
    desk.next()?.assert_joining(&[used(1)])?;
    Ok(())
}

#[test]
fn a_lost_link_is_told_by_the_name_of_its_agent() {
    assert_eq!(lost(1).to_string(), format!("the connection to the agent at {FAR} was lost"));
}

#[test]
fn an_agent_that_cannot_take_the_engine_just_now_is_waited_for_wherever_it_runs() -> Tested {
    let reason = "the agent serves as many engines as it can: end one of them first";
    for (name, (busy, site)) in [("desk", host("desk")), (FAR, far_host(FAR))] {
        let told = AgentTold::NotNow { call: 0, reason: reason.to_owned() };
        busy.set(Door { greeting: vec![told], ..Door::default() });
        let rig = rig(vec![site], vec![used(1)]);
        let model = decoder(&rig.agents, 1);
        let said = format!(
            "the agent at {name} cannot take this engine just now and is tried again 10 s after each try: {reason}"
        );
        assert_eq!(model.write(asked_crop(1)?).err(), Some(WorkerFault::NotNow(said.clone())));
        assert!(!model.standing().roomy);
        assert_eq!((busy.joins(), waited_for(&rig)), (1, Some(said)));
        drop(busy.next()?);
        busy.set(Door::default());
        rig.clock.advance(SILENCE);
        rejoin(&rig.agents);
        rig.settle();
        let mut back = busy.next()?;
        back.assert_joining(&[used(1)])?;
        let passed = write(&model, 2)?;
        let id = back.call()?.head.id;
        back.answer(id, written("amber"))?;
        assert_eq!(passed.finish()?, text("amber"));
    }
    Ok(())
}
