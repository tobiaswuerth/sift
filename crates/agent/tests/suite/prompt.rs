use std::time::Duration;

use sift_agent::machine::AgentEffect;
use sift_proto::asks::EngineAsk;
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};

use crate::rig::{
    CARD, Lane, Rig, call, card_and_processor, device, joined_with, load_order, loaded, package, rows, signed, start,
    tariff, waits, worker,
};

fn two_models_known() -> Rig {
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    rig.uses(1, 8, &package(2, ModelKind::Reading));
    rig
}

fn reading_load() -> [AgentEffect; 2] {
    let at = worker(ModelKind::Reading, CARD);
    [start(at), load_order(at, 2, &package(2, ModelKind::Reading))]
}

fn text_in_and_told_to_leave() -> Rig {
    let at = worker(ModelKind::Embedding, CARD);
    let mut rig = two_models_known();
    rig.ask(1, waits(7, 1_000));
    rig.news(at, loaded(1, &package(1, ModelKind::Embedding)));
    rig.ask(1, waits(7, 0));
    let effects = rig.tick();
    assert_eq!(effects, signed([AgentEffect::Order { worker: at, order: WorkerOrder::Unload { model: 1 } }]));
    rig
}

#[test]
fn a_second_model_whose_work_arrives_in_the_same_second_is_loaded_at_once_too() {
    let mut rig = two_models_known();
    let at = worker(ModelKind::Embedding, CARD);
    let text = load_order(at, 1, &package(1, ModelKind::Embedding));
    assert_eq!(rig.ask(1, waits(7, 1_000)), [start(at), text]);
    assert_eq!(rig.ask(1, waits(8, 1_000)), reading_load());
}

#[test]
fn after_a_model_was_told_to_leave_new_work_waits_for_the_next_tick_and_is_then_placed() {
    let mut rig = text_in_and_told_to_leave();
    assert_eq!(rig.ask(1, waits(8, 1_000)), []);
    assert_eq!(rig.tick(), signed(reading_load()));
}

#[test]
fn owed_work_of_no_units_plans_nothing() {
    let mut rig = two_models_known();
    assert_eq!(rig.ask(1, waits(7, 0)), []);
    assert_eq!(rig.tick(), signed([]));
}

fn declined_call() -> Rig {
    let text = package(1, ModelKind::Embedding);
    let mut rig = joined_with(vec![device(CARD, 1_000, 150)], tariff());
    rig.read(vec![device(CARD, 1_000, 1_000)]);
    rig.uses(1, 7, &text);
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rows())), []);
    rig
}

fn loads(effects: &[AgentEffect]) -> usize {
    let load = |effect: &&AgentEffect| matches!(effect, AgentEffect::Order { order: WorkerOrder::Load(_), .. });
    effects.iter().filter(load).count()
}

#[test]
fn a_call_the_planner_declined_is_planned_again_at_each_tick_though_no_reading_changes() {
    let mut rig = declined_call();
    assert_eq!(loads(&rig.tick()), 0);
    assert_eq!(loads(&rig.tick()), 0);
    rig.pass(Duration::from_mins(1));
    assert_eq!(loads(&rig.tick()), 1);
    assert_eq!(loads(&rig.tick()), 0);
}

#[test]
fn a_call_the_planner_declined_is_loaded_at_the_tick_after_a_reading_gives_room() {
    let text = package(1, ModelKind::Embedding);
    let at = worker(ModelKind::Embedding, CARD);
    let mut rig = joined_with(vec![device(CARD, 1_000, 150)], tariff());
    rig.uses(1, 7, &text);
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rows())), []);
    rig.pass(Duration::from_secs(60));
    assert_eq!(loads(&rig.tick()), 0);
    assert_eq!(rig.read(vec![device(CARD, 1_000, 1_000)]), []);
    let effects = rig.tick();
    assert_eq!(effects.get(1..), Some(&[start(at), load_order(at, 1, &text)][..]));
    assert_eq!(rig.ask(1, EngineAsk::Bye), [AgentEffect::Part { engine: 1 }]);
}

fn text_leaving_beside_a_ranking_model_at_work() -> Rig {
    let at = worker(ModelKind::Embedding, CARD);
    let mut rig = two_text_models();
    rig.ask(1, waits(7, 0));
    let effects = rig.tick();
    assert_eq!(effects, signed([AgentEffect::Order { worker: at, order: WorkerOrder::Unload { model: 1 } }]));
    rig
}

fn two_text_models() -> Rig {
    let at = worker(ModelKind::Embedding, CARD);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    rig.uses(1, 9, &package(2, ModelKind::Ranking));
    rig.ask(1, waits(7, 1_000));
    rig.ask(1, waits(9, 1_000));
    rig.news(at, loaded(1, &package(1, ModelKind::Embedding)));
    rig.news(at, loaded(2, &package(2, ModelKind::Ranking)));
    rig
}

fn calls_sent(effects: &[AgentEffect]) -> usize {
    let sent = |effect: &&AgentEffect| matches!(effect, AgentEffect::Order { order: WorkerOrder::Call(_), .. });
    effects.iter().filter(sent).count()
}

#[test]
fn a_model_wanted_again_while_it_leaves_still_serves_the_call_once_the_worker_loaded_it() {
    let text = package(1, ModelKind::Embedding);
    let at = worker(ModelKind::Embedding, CARD);
    let mut rig = text_leaving_beside_a_ranking_model_at_work();
    let mut effects = rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    effects.extend(rig.tick());
    effects.extend(rig.news(at, WorkerNews::Unloaded { model: 1 }));
    effects.extend(rig.tick());
    assert_eq!(effects.iter().filter(|effect| **effect == load_order(at, 1, &text)).count(), 1, "{effects:?}");
    let after = rig.news(at, loaded(1, &text));
    assert_eq!(calls_sent(&after), 1, "{effects:?} then {after:?}");
}
