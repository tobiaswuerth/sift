use std::time::Duration;

use sift_agent::machine::AgentEffect;
use sift_proto::asks::EngineAsk;
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};

use crate::rig::{
    CARD, CPU, GIB, LOAD, Lane, Rig, Tariff, answer, call, called, device, joined_with, load_order, loaded, order,
    package, quoted, rows, signed, start, waits, worker,
};

const UNREAD: u64 = u64::MAX >> 1;

fn large_tariff(bytes: u64) -> Tariff {
    Tariff(Box::new(move |package, device| Ok(quoted(package, device, bytes, LOAD))))
}

fn waiting_on_card(bytes: u64, free: u64) -> (Rig, Vec<AgentEffect>) {
    let mut rig = joined_with(vec![device(CARD, 1_000, free)], large_tariff(bytes));
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    let effects = rig.ask(1, waits(7, 1_000));
    (rig, effects)
}

fn loading(effects: &[AgentEffect]) -> usize {
    let load = |effect: &&AgentEffect| matches!(effect, AgentEffect::Order { order: WorkerOrder::Load(_), .. });
    effects.iter().filter(load).count()
}

#[test]
fn a_model_that_fills_the_free_memory_but_a_tenth_is_loaded_and_one_byte_more_is_not() {
    assert_eq!(loading(&waiting_on_card(900, 1_000).1), 1);
    assert_eq!(loading(&waiting_on_card(901, 1_000).1), 0);
    assert_eq!(loading(&waiting_on_card(400, 500).1), 1);
    assert_eq!(loading(&waiting_on_card(401, 500).1), 0);
}

#[test]
fn a_model_without_room_is_loaded_once_another_program_frees_the_memory() {
    let (mut rig, effects) = waiting_on_card(500, 200);
    assert_eq!(effects, []);
    rig.pass(Duration::from_mins(1));
    rig.read(vec![device(CARD, 1_000, 1_000)]);
    let at = worker(ModelKind::Embedding, CARD);
    let after = rig.tick();
    let embedding = package(1, ModelKind::Embedding);
    assert_eq!(after, signed([start(at), load_order(at, 1, &embedding)]));
}

fn two_loaded() -> Rig {
    let (embedding, reading) = (package(1, ModelKind::Embedding), package(2, ModelKind::Reading));
    let mut rig = joined_with(vec![device(CARD, 1_000, 1_000)], large_tariff(100));
    rig.ask(1, EngineAsk::Works { busy: true });
    rig.uses(1, 7, &embedding);
    rig.uses(1, 8, &reading);
    rig.ask(1, waits(7, 1_000));
    rig.ask(1, waits(8, 1_000));
    rig.tick();
    rig.news(worker(ModelKind::Embedding, CARD), loaded(1, &embedding));
    rig.news(worker(ModelKind::Reading, CARD), loaded(2, &reading));
    rig.read(vec![device(CARD, 1_000, 800)]);
    rig.ask(1, waits(8, 0));
    rig.tick();
    rig
}

#[test]
fn when_another_program_takes_memory_the_model_without_work_gives_way() {
    let mut rig = two_loaded();
    let at = worker(ModelKind::Reading, CARD);
    let effects = rig.read(vec![device(CARD, 1_000, 50)]);
    assert_eq!(effects, [order(at, WorkerOrder::Unload { model: 2 })]);
}

#[test]
fn a_reading_that_keeps_the_tenth_free_unloads_nothing() {
    let mut rig = two_loaded();
    assert_eq!(rig.read(vec![device(CARD, 1_000, 100)]), []);
}

#[test]
fn when_both_models_work_and_less_than_a_tenth_is_free_one_still_gives_way() {
    let mut rig = two_loaded();
    rig.ask(1, waits(8, 1_000));
    rig.tick();
    let effects = rig.read(vec![device(CARD, 1_000, 50)]);
    let unloads = effects
        .iter()
        .filter(|effect| matches!(effect, AgentEffect::Order { order: WorkerOrder::Unload { .. }, .. }))
        .count();
    assert_eq!(unloads, 1);
}

fn swapped_out() -> Rig {
    let (embedding, reading) = (package(1, ModelKind::Embedding), package(2, ModelKind::Reading));
    let mut rig = joined_with(vec![device(CARD, 1_000, 1_000)], large_tariff(600));
    rig.uses(1, 7, &embedding);
    rig.uses(1, 8, &reading);
    rig.ask(1, waits(7, 1_000));
    rig.tick();
    rig.news(worker(ModelKind::Embedding, CARD), loaded(1, &embedding));
    rig.pass(Duration::from_secs(1));
    rig.read(vec![device(CARD, 1_000, 400)]);
    rig.ask(1, waits(7, 0));
    rig.ask(1, waits(8, 1_000));
    rig
}

#[test]
fn a_model_that_replaces_another_is_loaded_once_the_memory_of_the_first_is_read_free() {
    let mut rig = swapped_out();
    let mut effects = rig.tick();
    effects.extend(rig.news(worker(ModelKind::Embedding, CARD), WorkerNews::Unloaded { model: 1 }));
    rig.pass(Duration::from_secs(1));
    effects.extend(rig.read(vec![device(CARD, 1_000, 1_000)]));
    effects.extend(rig.tick());
    let at = worker(ModelKind::Reading, CARD);
    let load = load_order(at, 2, &package(2, ModelKind::Reading));
    assert!(effects.contains(&load), "{effects:?}");
}

#[test]
fn a_search_for_a_model_that_leaves_a_device_does_not_hold_the_bulk_calls_back_there() {
    let (embedding, ranking) = (package(1, ModelKind::Embedding), package(2, ModelKind::Ranking));
    let at = worker(ModelKind::Embedding, CARD);
    let mut rig = joined_with(vec![device(CARD, 1_000, 1_000)], large_tariff(100));
    rig.uses(1, 7, &embedding);
    rig.uses(1, 8, &ranking);
    rig.ask(1, waits(7, 1_000));
    rig.ask(1, waits(8, 1_000));
    rig.news(at, loaded(1, &embedding));
    rig.news(at, loaded(2, &ranking));
    rig.ask(1, call(100, 8, Lane::Bulk, rows()));
    rig.news(at, answer(1));
    assert_eq!(rig.ask(1, EngineAsk::Renew { model: 8 }), [order(at, WorkerOrder::Unload { model: 2 })]);
    assert_eq!(rig.ask(1, call(200, 8, Lane::Search, rows())), []);
    assert_eq!(rig.ask(1, call(101, 7, Lane::Bulk, rows())), [called(at, 2, 1, Lane::Bulk, rows())]);
}

#[test]
fn a_processor_whose_memory_is_first_read_after_a_reading_that_failed_takes_a_model() {
    let mut rig = joined_with(vec![device(CPU, UNREAD, UNREAD)], large_tariff(GIB));
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    rig.read(vec![device(CPU, 16 * GIB, 12 * GIB)]);
    assert_eq!(loading(&rig.ask(1, waits(7, 1_000))), 1);
}

#[test]
fn a_model_loaded_on_a_processor_whose_memory_was_not_read_stays_once_it_is() {
    let text = package(1, ModelKind::Embedding);
    let at = worker(ModelKind::Embedding, CPU);
    let mut rig = joined_with(vec![device(CPU, UNREAD, UNREAD)], large_tariff(GIB));
    rig.uses(1, 7, &text);
    assert_eq!(rig.ask(1, waits(7, 1_000)), [start(at), load_order(at, 1, &text)]);
    rig.news(at, loaded(1, &text));
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.news(at, answer(1));
    assert_eq!(rig.read(vec![device(CPU, 16 * GIB, 12 * GIB)]), []);
    assert_eq!(rig.tick(), signed([]));
}

#[test]
fn a_total_that_is_read_anew_is_planned_with_though_as_much_is_free_as_before() {
    let (mut rig, effects) = waiting_on_card(450, 500);
    assert_eq!(effects, []);
    rig.read(vec![device(CARD, 500, 500)]);
    assert_eq!(loading(&rig.tick()), 1);
}
