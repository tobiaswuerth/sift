use std::time::Duration;

use sift_agent::known::WorkerKey;
use sift_agent::machine::{AgentEffect, AgentEvent};
use sift_proto::agent::{AgentTold, HostingStands};
use sift_proto::asks::EngineAsk;
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};

use crate::rig::{
    CARD, CPU, GIB, LOAD, Lane, Rig, Tariff, call, called, crops, device, end, facts_told, joined_with, load_order,
    loaded, order, package, quoted, signed, start, tell, waits, worker,
};

pub(crate) const TOTAL: u64 = 24 * GIB;
pub(crate) const SMALL: u64 = GIB;
const LARGE: u64 = 10 * GIB;
pub(crate) const NO_ROOM: &str = "card 0 could not load it: out of memory";

pub(crate) fn sized() -> Tariff {
    Tariff(Box::new(|package, device| {
        let bytes = if package.kind == ModelKind::Embedding { SMALL } else { LARGE };
        Ok(quoted(package, device, bytes, LOAD))
    }))
}

pub(crate) fn embedder() -> WorkerKey {
    worker(ModelKind::Embedding, CARD)
}

pub(crate) fn reader() -> WorkerKey {
    worker(ModelKind::Reading, CARD)
}

pub(crate) fn free(rig: &mut Rig, bytes: u64) {
    rig.read(vec![device(CARD, TOTAL, bytes)]);
}

pub(crate) fn out_of_memory() -> WorkerNews {
    WorkerNews::Failed { call: 0, model: 2, reason: "out of memory".to_owned() }
}

pub(crate) fn loading_beside_a_small_one() -> Rig {
    let (embedding, reading) = (package(1, ModelKind::Embedding), package(2, ModelKind::Reading));
    let mut rig = joined_with(vec![device(CARD, TOTAL, TOTAL)], sized());
    rig.ask(1, EngineAsk::Works { busy: true });
    rig.uses(1, 7, &embedding);
    rig.uses(1, 8, &reading);
    rig.ask(1, waits(7, 1_000));
    rig.news(embedder(), loaded(1, &embedding));
    free(&mut rig, TOTAL - SMALL);
    rig.ask(1, waits(7, 0));
    let ordered = rig.ask(1, call(100, 8, Lane::Bulk, crops()));
    assert_eq!(ordered, [start(reader()), load_order(reader(), 2, &reading)]);
    rig
}

pub(crate) fn nowhere_and_why(rig: &mut Rig) -> Vec<(HostingStands, String)> {
    let mut found = Vec::new();
    for effect in rig.ask(1, EngineAsk::Status) {
        if let AgentEffect::Tell { told: AgentTold::State(state), .. } = effect {
            let nowhere = |stands: HostingStands| matches!(stands, HostingStands::Out | HostingStands::Awaited);
            let lying = state.hostings.into_iter().filter(|hosting| nowhere(hosting.stands));
            found.extend(lying.map(|hosting| (hosting.stands, hosting.why)));
        }
    }
    found
}

pub(crate) fn assert_asked_alone(rig: &mut Rig) {
    free(rig, TOTAL - SMALL);
    assert_eq!(rig.tick(), signed([order(embedder(), WorkerOrder::Unload { model: 1 })]));
    assert_eq!(rig.news(embedder(), WorkerNews::Unloaded { model: 1 }), [end(embedder())]);
    free(rig, TOTAL);
    let again = signed([start(reader()), load_order(reader(), 2, &package(2, ModelKind::Reading))]);
    assert_eq!(rig.tick(), again);
}

pub(crate) fn unable(call: u64, why: &str) -> AgentEffect {
    let reason = format!("the model cannot be loaded on any device of this agent: {why}");
    tell(1, AgentTold::Unable { call, model: 8, reason })
}

#[test]
fn a_model_that_fails_beside_a_small_one_and_then_alone_too_is_told_as_unable_with_the_reason() {
    let mut rig = loading_beside_a_small_one();
    assert_eq!(rig.news(reader(), out_of_memory()), [end(reader())]);
    assert_asked_alone(&mut rig);
    let told = [end(reader()), unable(100, NO_ROOM), unable(0, NO_ROOM)];
    assert_eq!(rig.news(reader(), out_of_memory()), told);
}

#[test]
fn a_model_that_failed_beside_a_small_one_runs_its_call_once_it_has_landed_alone() {
    let mut rig = loading_beside_a_small_one();
    rig.news(reader(), out_of_memory());
    assert_asked_alone(&mut rig);
    let reading = package(2, ModelKind::Reading);
    let landed = [facts_told(1, 8, &reading, 8), called(reader(), 1, 2, Lane::Bulk, crops())];
    assert_eq!(rig.news(reader(), loaded(2, &reading)), landed);
}

#[test]
fn status_tells_why_a_model_without_room_lies_nowhere_until_it_lands() {
    let mut rig = loading_beside_a_small_one();
    rig.news(reader(), out_of_memory());
    assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Awaited, NO_ROOM.to_owned())]);
    assert_asked_alone(&mut rig);
    rig.news(reader(), loaded(2, &package(2, ModelKind::Reading)));
    rig.news(reader(), WorkerNews::Unloaded { model: 2 });
    assert_eq!(nowhere_and_why(&mut rig), []);
}

#[test]
fn a_model_without_room_on_a_card_that_landed_on_the_processor_is_no_longer_told_as_refused() {
    let reading = package(2, ModelKind::Reading);
    let mut rig = loading_beside_a_small_one();
    rig.news(reader(), out_of_memory());
    let on_processor = worker(ModelKind::Reading, CPU);
    let moved = rig.read(vec![device(CARD, TOTAL, 0), device(CPU, TOTAL, TOTAL)]);
    assert!(moved.contains(&load_order(on_processor, 2, &reading)), "{moved:?}");
    rig.news(on_processor, loaded(2, &reading));
    rig.news(on_processor, WorkerNews::Unloaded { model: 2 });
    assert_eq!(nowhere_and_why(&mut rig), []);
}

#[test]
fn a_model_that_a_device_refused_for_good_is_not_told_as_out_while_another_device_may_load_it() {
    let reading = package(2, ModelKind::Reading);
    let mut rig = joined_with(vec![device(CARD, TOTAL, TOTAL), device(CPU, TOTAL, 0)], sized());
    rig.uses(1, 9, &package(1, ModelKind::Embedding));
    rig.uses(1, 8, &reading);
    rig.ask(1, waits(8, 1_000));
    rig.news(reader(), out_of_memory());
    assert_eq!(nowhere_and_why(&mut rig), []);
}

#[test]
fn a_model_on_another_device_does_not_excuse_a_load_that_fails_alone_on_its_own() {
    let (embedding, reading) = (package(1, ModelKind::Embedding), package(2, ModelKind::Reading));
    let on_processor = worker(ModelKind::Embedding, CPU);
    let mut rig = joined_with(vec![device(CARD, TOTAL, 0), device(CPU, 2 * GIB, 2 * GIB)], sized());
    rig.ask(1, EngineAsk::Works { busy: true });
    rig.uses(1, 7, &embedding);
    rig.uses(1, 8, &reading);
    assert_eq!(rig.ask(1, waits(7, 1)), [start(on_processor), load_order(on_processor, 1, &embedding)]);
    rig.news(on_processor, loaded(1, &embedding));
    rig.ask(1, waits(7, 0));
    rig.pass(Duration::from_secs(1));
    assert_eq!(rig.read(vec![device(CARD, TOTAL, TOTAL), device(CPU, 2 * GIB, GIB)]), []);
    let ordered = rig.ask(1, call(100, 8, Lane::Bulk, crops()));
    assert_eq!(ordered, [start(reader()), load_order(reader(), 2, &reading)]);
    assert_eq!(rig.news(reader(), out_of_memory()), [end(reader())]);
    assert_eq!(nowhere_and_why(&mut rig), []);
}

fn ended(why: &str) -> AgentEvent {
    AgentEvent::Ended { worker: reader(), why: why.to_owned() }
}

#[test]
fn a_worker_that_dies_during_a_load_beside_another_model_keeps_the_form_and_one_that_dies_alone_loses_it() {
    let mut rig = loading_beside_a_small_one();
    assert_eq!(rig.feed(ended("it crashed")), [end(reader())]);
    assert_asked_alone(&mut rig);
    let why = "card 0 could not load it: it crashed";
    assert_eq!(rig.feed(ended("it crashed")), [end(reader()), unable(100, why), unable(0, why)]);
}
