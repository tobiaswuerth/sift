use sift_agent::known::MOST_MODELS;
use sift_agent::machine::{AgentEffect, AgentEvent, MOST_ENGINES};
use sift_agent::reading::MOST_DEVICES_READ;
use sift_proto::agent::{AgentTold, DeviceFacts};
use sift_proto::asks::EngineAsk;
use sift_proto::worker::{ModelKind, VERSION};

use crate::rig::{
    CARD, GIB, Lane, Rig, answer, answered, call, called, card_and_processor, device, embedding_in, facts_told,
    joined_with, package, rows, tariff, tell, worker,
};

fn devices_told() -> Vec<DeviceFacts> {
    card_and_processor()
        .into_iter()
        .map(|read| DeviceFacts {
            card: (read.place == CARD).then_some(0),
            name: read.name,
            total: read.total,
            free: Some(read.free),
        })
        .collect()
}

#[test]
fn an_engine_that_joins_is_told_the_devices_and_a_second_one_too() {
    let mut rig = Rig::new(tariff());
    assert_eq!(rig.read(card_and_processor()), []);
    let told = AgentTold::Joined { version: VERSION, devices: devices_told() };
    assert_eq!(rig.join(1), [tell(1, told.clone())]);
    assert_eq!(rig.join(2), [tell(2, told)]);
}

#[test]
fn a_reading_of_more_devices_than_the_bound_keeps_the_bound() {
    let many = (0..=MOST_DEVICES_READ).map(|number| device(number_of(number), GIB, GIB)).collect();
    let mut rig = Rig::new(tariff());
    rig.read(many);
    let told = rig.join(1);
    let held = told.iter().filter_map(|effect| {
        if let AgentEffect::Tell { told: AgentTold::Joined { devices, .. }, .. } = effect {
            Some(devices.len())
        } else {
            None
        }
    });
    assert_eq!(held.collect::<Vec<_>>(), [MOST_DEVICES_READ]);
}

fn number_of(number: usize) -> sift_plan::hosting::DevicePlace {
    sift_plan::hosting::DevicePlace::Card(u32::try_from(number).unwrap_or(0))
}

#[test]
fn an_agent_is_idle_only_with_no_engine_and_no_worker() {
    let mut rig = Rig::new(tariff());
    assert!(rig.machine.idle());
    rig.join(1);
    assert!(!rig.machine.idle());
    assert_eq!(rig.ask(1, EngineAsk::Bye), [AgentEffect::Part { engine: 1 }]);
    assert!(rig.machine.idle());
}

#[test]
fn an_agent_that_holds_a_worker_is_not_idle_after_the_engine_left() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.feed(AgentEvent::Left { engine: 1 });
    assert!(!rig.machine.idle());
}

#[test]
fn an_engine_past_the_bound_is_put_off_and_parted() {
    let mut rig = Rig::new(tariff());
    let bound = u32::try_from(MOST_ENGINES).unwrap_or(0);
    for engine in 1..=bound {
        assert_eq!(rig.join(engine).len(), 1);
    }
    let reason = "the agent serves as many engines as it can: end one of them first".to_owned();
    let refused = tell(bound + 1, AgentTold::NotNow { call: 0, reason });
    assert_eq!(rig.join(bound + 1), [refused, AgentEffect::Part { engine: bound + 1 }]);
}

#[test]
fn a_call_for_a_model_the_engine_never_named_is_refused() {
    let mut rig = joined_with(card_and_processor(), tariff());
    let reason = "the engine did not say which package that model is: use the same sift on both ends".to_owned();
    assert_eq!(rig.ask(1, call(100, 9, Lane::Bulk, rows())), [tell(1, AgentTold::Refused { call: 100, reason })]);
}

#[test]
fn a_model_more_than_the_agent_can_hold_or_than_one_engine_may_name_is_refused_with_the_reason() {
    let mut rig = joined_with(card_and_processor(), tariff());
    let bound = u8::try_from(MOST_MODELS).unwrap_or(0);
    for number in 1..=bound {
        assert_eq!(rig.uses(1, u32::from(number), &package(number, ModelKind::Embedding)), []);
    }
    let reason =
        "the agent knows as many models as it can hold: end it on its machine with `sift agent --end`; sift's own \
         agent is started anew by the next call, one that listens is started there by hand"
            .to_owned();
    let past = package(bound + 1, ModelKind::Embedding);
    let refused = [tell(1, AgentTold::Refused { call: 0, reason })];
    assert_eq!(rig.uses(1, 200, &past), refused);
    assert_eq!(rig.uses(1, 201, &package(1, ModelKind::Embedding)), refused);
    assert_eq!(rig.uses(1, 1, &package(1, ModelKind::Embedding)), []);
    rig.join(2);
    assert_eq!(rig.uses(2, 201, &package(1, ModelKind::Embedding)), []);
}

#[test]
fn an_engine_that_names_a_loaded_model_is_told_its_facts_alone() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.join(2);
    let text = package(1, ModelKind::Embedding);
    assert_eq!(rig.uses(2, 3, &text), [facts_told(2, 3, &text, 2)]);
}

fn two_engines_on_one_model() -> Rig {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.join(2);
    rig.uses(2, 3, &package(1, ModelKind::Embedding));
    rig
}

#[test]
fn an_engine_that_leaves_takes_its_queued_calls_with_it() {
    let mut rig = two_engines_on_one_model();
    let at = worker(ModelKind::Embedding, CARD);
    assert_eq!(rig.ask(2, call(200, 3, Lane::Bulk, rows())), [called(at, 1, 1, Lane::Bulk, rows())]);
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rows())), []);
    assert_eq!(rig.ask(1, call(101, 7, Lane::Bulk, rows())), []);
    assert_eq!(rig.ask(2, call(201, 3, Lane::Bulk, rows())), []);
    assert_eq!(rig.feed(AgentEvent::Left { engine: 1 }), []);
    assert_eq!(rig.news(at, answer(1)), [answered(2, 200), called(at, 2, 1, Lane::Bulk, rows())]);
    assert_eq!(rig.news(at, answer(2)), [answered(2, 201)]);
}

#[test]
fn the_answer_to_a_call_of_an_engine_that_left_is_dropped() {
    let mut rig = two_engines_on_one_model();
    let at = worker(ModelKind::Embedding, CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.feed(AgentEvent::Left { engine: 1 });
    assert_eq!(rig.news(at, answer(1)), []);
}

#[test]
fn a_bye_parts_the_engine_and_drops_its_queued_calls() {
    let mut rig = two_engines_on_one_model();
    let at = worker(ModelKind::Embedding, CARD);
    rig.ask(2, call(200, 3, Lane::Bulk, rows()));
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    assert_eq!(rig.ask(1, EngineAsk::Bye), [AgentEffect::Part { engine: 1 }]);
    assert_eq!(rig.news(at, answer(1)), [answered(2, 200)]);
}

#[test]
fn an_engine_that_asks_for_the_end_closes_the_agent_and_nothing_else() {
    let mut rig = joined_with(card_and_processor(), tariff());
    assert_eq!(rig.ask(1, EngineAsk::End), [AgentEffect::Close]);
}
