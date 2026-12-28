use std::time::Duration;

use sift_agent::known::{DeviceRead, WorkerKey};
use sift_agent::machine::{AgentEffect, AgentEvent};
use sift_proto::asks::EngineAsk;
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};

use crate::rig::{
    CARD, Lane, Rig, Tariff, answer, answered, call, crops, device, end, joined_with, load_order, loaded, order,
    package, quiet_sign, quoted, rows, signed, start, tell, waits, worker,
};

const SHORT_CARD: u64 = 1_000;

fn card_alone(free: u64) -> Vec<DeviceRead> {
    vec![device(CARD, SHORT_CARD, free)]
}

fn sized(bytes: u64) -> Tariff {
    Tariff(Box::new(move |package, device| Ok(quoted(package, device, bytes, crate::rig::LOAD))))
}

fn rowed() -> WorkerKey {
    worker(ModelKind::Embedding, CARD)
}

fn reader() -> WorkerKey {
    worker(ModelKind::Reading, CARD)
}

#[test]
fn a_model_busy_without_a_break_gives_way_to_a_sought_model_that_does_not_fit_after_its_one_call_in_hand() {
    let (text, ranking) = (package(1, ModelKind::Embedding), package(2, ModelKind::Ranking));
    let mut rig = joined_with(card_alone(SHORT_CARD), sized(600));
    rig.uses(1, 7, &text);
    rig.uses(1, 8, &ranking);
    rig.ask(1, waits(7, 1_000_000));
    rig.news(rowed(), loaded(1, &text));
    rig.read(card_alone(400));
    for id in 100..104 {
        rig.ask(1, call(id, 7, Lane::Bulk, rows()));
    }
    assert_eq!(rig.sought(1, &[8]), []);
    let effects = rig.news(rowed(), answer(1));
    assert_eq!(effects, [answered(1, 100), order(rowed(), WorkerOrder::Unload { model: 1 })]);
    assert_eq!(rig.news(rowed(), WorkerNews::Unloaded { model: 1 }), [end(rowed())]);
    rig.pass(Duration::from_secs(1));
    assert_eq!(rig.read(card_alone(SHORT_CARD)), []);
    assert_eq!(rig.tick(), signed([start(rowed()), load_order(rowed(), 2, &ranking)]));
}

fn reading_with_pooled_crops() -> Rig {
    let (reading, text) = (package(1, ModelKind::Reading), package(2, ModelKind::Embedding));
    let mut rig = joined_with(card_alone(SHORT_CARD), sized(600));
    rig.uses(1, 7, &reading);
    rig.uses(1, 8, &text);
    rig.ask(1, waits(7, 1_000_000));
    rig.news(reader(), loaded(1, &reading));
    rig.read(card_alone(400));
    for id in 100..103 {
        assert_eq!(rig.ask(1, call(id, 7, Lane::Bulk, crops())).len(), 1);
    }
    rig
}

fn turns_until_the_pool_is_empty(rig: &mut Rig) -> Vec<AgentEffect> {
    let mut seen = rig.news(reader(), WorkerNews::Waits { model: 1 });
    if seen.contains(&order(reader(), WorkerOrder::Turn { model: 1 })) {
        for agent in 1..=3 {
            seen.extend(rig.news(reader(), answer(agent)));
        }
        seen.extend(rig.news(reader(), WorkerNews::Turned { model: 1, micros: 100, waits: false }));
    }
    seen
}

#[test]
fn a_decoder_with_crops_in_its_pool_gives_way_to_a_sought_model_once_they_are_read() {
    let text = package(2, ModelKind::Embedding);
    let mut rig = reading_with_pooled_crops();
    assert_eq!(rig.sought(1, &[8]), []);
    let mut effects = turns_until_the_pool_is_empty(&mut rig);
    effects.extend(rig.news(reader(), WorkerNews::Unloaded { model: 1 }));
    rig.pass(Duration::from_secs(1));
    effects.extend(rig.read(card_alone(SHORT_CARD)));
    effects.extend(rig.tick());
    assert!(effects.contains(&load_order(rowed(), 2, &text)), "{effects:?}");
    assert!(effects.contains(&answered(1, 102)), "{effects:?}");
}

fn three_in() -> Rig {
    let kinds = [ModelKind::Embedding, ModelKind::Reading, ModelKind::Describing];
    let mut rig = joined_with(card_alone(SHORT_CARD), sized(200));
    rig.ask(1, EngineAsk::Works { busy: true });
    for (number, kind) in (7..).zip(kinds) {
        rig.uses(1, number, &package(number_of(number), kind));
        rig.ask(1, waits(number, 1_000));
    }
    for (model, kind) in (1..).zip(kinds) {
        rig.news(worker(kind, CARD), loaded(model, &package(number_of(model.saturating_add(6)), kind)));
    }
    rig
}

fn number_of(number: u32) -> u8 {
    u8::try_from(number).unwrap_or(0)
}

fn unloads(effects: &[AgentEffect]) -> usize {
    let unload = |effect: &&AgentEffect| matches!(effect, AgentEffect::Order { order: WorkerOrder::Unload { .. }, .. });
    effects.iter().filter(unload).count()
}

#[test]
fn one_memory_shortage_unloads_only_what_covers_it_also_at_the_next_reading() {
    let mut rig = three_in();
    rig.pass(Duration::from_secs(1));
    assert_eq!(unloads(&rig.read(card_alone(50))), 1);
    rig.pass(Duration::from_secs(1));
    let mut later = rig.read(card_alone(50));
    later.extend(rig.tick());
    assert_eq!(unloads(&later), 0);
}

#[test]
fn work_that_fits_is_given_a_place_though_another_model_can_never_be_hosted() {
    let tariff = Tariff(Box::new(|package, device| {
        let bytes = if package.kind == ModelKind::Reading { 5_000 } else { 100 };
        Ok(quoted(package, device, bytes, crate::rig::LOAD))
    }));
    let mut rig = joined_with(card_alone(SHORT_CARD), tariff);
    let text = package(2, ModelKind::Embedding);
    rig.uses(1, 7, &package(1, ModelKind::Reading));
    rig.uses(1, 8, &text);
    let mut effects = rig.ask(1, waits(7, 1_000_000));
    effects.extend(rig.ask(1, waits(8, 1)));
    effects.extend(rig.tick());
    assert!(effects.contains(&load_order(rowed(), 2, &text)), "{effects:?}");
}

#[test]
fn a_sign_reaches_every_joined_engine_at_every_tick() {
    let mut rig = joined_with(card_alone(SHORT_CARD), sized(100));
    rig.join(2);
    rig.join(3);
    for _ in 0..2 {
        rig.pass(Duration::from_secs(1));
        assert_eq!(rig.tick(), [quiet_sign(1), quiet_sign(2), quiet_sign(3)]);
    }
}

#[test]
fn a_reading_taken_while_one_model_loads_does_not_keep_the_next_from_being_placed_beside_it() {
    let (text, reading) = (package(1, ModelKind::Embedding), package(2, ModelKind::Reading));
    let mut rig = joined_with(card_alone(SHORT_CARD), sized(400));
    rig.uses(1, 7, &text);
    rig.uses(1, 8, &reading);
    rig.ask(1, waits(7, 1_000));
    rig.read(card_alone(600));
    rig.news(rowed(), loaded(1, &text));
    let mut effects = rig.ask(1, call(100, 8, Lane::Bulk, crops()));
    effects.extend(rig.tick());
    assert!(!effects.contains(&load_order(reader(), 2, &reading)), "{effects:?}");
    effects.extend(rig.read(card_alone(600)));
    effects.extend(rig.tick());
    assert!(effects.contains(&load_order(reader(), 2, &reading)), "{effects:?}");
    assert_eq!(unloads(&effects), 0);
}

fn crops_pooled(count: u64, free_after_load: u64) -> Rig {
    let reading = package(1, ModelKind::Reading);
    let mut rig = joined_with(card_alone(SHORT_CARD), sized(600));
    rig.uses(1, 7, &reading);
    rig.ask(1, waits(7, 1_000_000));
    rig.news(reader(), loaded(1, &reading));
    rig.read(card_alone(free_after_load));
    for id in 0..count {
        rig.ask(1, call(100_u64.saturating_add(id), 7, Lane::Bulk, crops()));
    }
    rig
}

fn turn() -> AgentEffect {
    order(reader(), WorkerOrder::Turn { model: 1 })
}

fn unload_reader() -> AgentEffect {
    order(reader(), WorkerOrder::Unload { model: 1 })
}

fn read_in_turns(rig: &mut Rig) -> Vec<AgentEffect> {
    assert_eq!(rig.news(reader(), WorkerNews::Waits { model: 1 }), [turn()]);
    for agent in 1..=4 {
        assert_eq!(rig.news(reader(), answer(agent)), [answered(1, 99_u64.saturating_add(agent))]);
    }
    assert_eq!(rig.news(reader(), WorkerNews::Turned { model: 1, micros: 100, waits: true }), [turn()]);
    for agent in 5..=7 {
        assert_eq!(rig.news(reader(), answer(agent)), [answered(1, 99_u64.saturating_add(agent))]);
    }
    let mut effects = rig.news(reader(), answer(8));
    effects.extend(rig.news(reader(), WorkerNews::Turned { model: 1, micros: 100, waits: false }));
    effects
}

#[test]
fn a_draining_decoder_keeps_getting_turns_until_its_pool_is_read_and_then_leaves() {
    let text = package(2, ModelKind::Embedding);
    let mut rig = crops_pooled(10, 400);
    rig.uses(1, 8, &text);
    assert_eq!(rig.sought(1, &[8]), []);
    let effects = read_in_turns(&mut rig);
    assert_eq!(effects, [answered(1, 107), unload_reader()]);
}

#[test]
fn a_decoder_chosen_to_give_way_in_a_memory_shortage_reads_its_pool_and_then_leaves() {
    let mut rig = crops_pooled(10, 400);
    rig.pass(Duration::from_secs(1));
    assert_eq!(rig.read(card_alone(50)), []);
    let effects = read_in_turns(&mut rig);
    assert_eq!(effects, [answered(1, 107), unload_reader()]);
}

#[test]
fn a_refusal_that_ends_a_draining_models_last_call_is_followed_by_its_leaving_at_once() {
    let (text, ranking) = (package(1, ModelKind::Embedding), package(2, ModelKind::Ranking));
    let mut rig = joined_with(card_alone(SHORT_CARD), sized(600));
    rig.uses(1, 7, &text);
    rig.uses(1, 8, &ranking);
    rig.ask(1, waits(7, 1_000_000));
    rig.news(rowed(), loaded(1, &text));
    rig.read(card_alone(400));
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.sought(1, &[8]);
    let effects = rig.news(rowed(), WorkerNews::Refused { call: 1, reason: "too long".to_owned() });
    let refused = tell(1, sift_proto::agent::AgentTold::Refused { call: 100, reason: "too long".to_owned() });
    assert_eq!(effects, [refused, order(rowed(), WorkerOrder::Unload { model: 1 })]);
}

fn two_loading(slow: Duration) -> Rig {
    let tariff = Tariff(Box::new(move |package, device| {
        let load = if package.kind == ModelKind::Ranking { slow } else { crate::rig::LOAD };
        Ok(quoted(package, device, 100, load))
    }));
    let mut rig = joined_with(card_alone(SHORT_CARD), tariff);
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    rig.uses(1, 8, &package(2, ModelKind::Ranking));
    rig.sought(1, &[7]);
    rig.sought(1, &[8]);
    rig
}

fn reloaded(effects: &[AgentEffect]) -> [bool; 2] {
    let (text, ranking) = (package(1, ModelKind::Embedding), package(2, ModelKind::Ranking));
    [effects.contains(&load_order(rowed(), 1, &text)), effects.contains(&load_order(rowed(), 2, &ranking))]
}

#[test]
fn a_worker_that_ends_while_two_models_load_blames_neither() {
    let mut rig = two_loading(Duration::from_millis(1));
    let effects = rig.feed(AgentEvent::Ended { worker: rowed(), why: "gone".to_owned() });
    assert_eq!(reloaded(&effects), [true, true]);
}

#[test]
fn an_overdue_load_blames_only_itself() {
    let mut rig = two_loading(Duration::from_hours(1));
    rig.pass(Duration::from_secs(2));
    assert_eq!(reloaded(&rig.tick()), [false, true]);
}

#[test]
fn a_load_that_fails_beside_another_model_is_tried_again_once_that_model_gave_its_memory_back() {
    let (text, ranking) = (package(1, ModelKind::Embedding), package(2, ModelKind::Ranking));
    let mut rig = joined_with(card_alone(SHORT_CARD), sized(300));
    rig.uses(1, 7, &text);
    rig.uses(1, 8, &ranking);
    rig.ask(1, waits(7, 1_000));
    rig.news(rowed(), loaded(1, &text));
    rig.read(card_alone(700));
    assert_eq!(rig.ask(1, waits(8, 1_000)), [load_order(rowed(), 2, &ranking)]);
    let reason = "out of memory".to_owned();
    assert_eq!(rig.news(rowed(), WorkerNews::Failed { call: 0, model: 2, reason }), []);
    rig.read(card_alone(700));
    rig.ask(1, waits(7, 0));
    assert_eq!(rig.tick(), signed([order(rowed(), WorkerOrder::Unload { model: 1 })]));
    assert_eq!(rig.news(rowed(), WorkerNews::Unloaded { model: 1 }), [end(rowed())]);
    rig.pass(Duration::from_secs(1));
    rig.read(card_alone(SHORT_CARD));
    assert_eq!(rig.tick(), signed([start(rowed()), load_order(rowed(), 2, &ranking)]));
}
