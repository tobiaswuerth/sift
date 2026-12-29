use std::time::Duration;

use sift_agent::known::WorkerKey;
use sift_agent::machine::{AgentEffect, AgentEvent};
use sift_model::unfit::Unfit;
use sift_proto::agent::{AgentTold, HostingStands};
use sift_proto::asks::EngineAsk;
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};

use crate::folders::whys;
use crate::rig::{
    CARD, CPU, GIB, LOAD, Lane, Rig, Tariff, answer, call, called, crops, device, end, facts_told, joined_with,
    load_order, loaded, order, package, quoted, rows, signed, start, tell, waits, worker,
};

pub(crate) const TOTAL: u64 = 24 * GIB;
pub(crate) const SMALL: u64 = GIB;
const LARGE: u64 = 10 * GIB;
pub(crate) const NO_ROOM: &str = "card 0 could not load it: out of memory";
pub(crate) const CARD_LACKS: &str = "card 0 has too little memory free for it: it is loaded once 13.4 GB are free there, with the tenth that stays free, and 1.0 GB are now, counting what sift's own models hold";
const TIGHT: &str = "card 0 could not load it: out of memory; the processor has too little memory free for it: it is loaded once 13.4 GB are free there, with the \
     tenth that stays free, and 0.0 GB are now, counting what sift's own models hold";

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
fn a_model_without_room_on_a_card_that_landed_on_the_processor_is_told_nowhere_once_nothing_wants_it() {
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
    assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Awaited, TIGHT.to_owned())]);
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
    let why = format!(
        "{NO_ROOM}; the processor is too small for it: it takes at least 10.8 GB, and beyond the tenth kept \
         free the processor has 1.9 GB"
    );
    assert_eq!(rig.news(reader(), out_of_memory()), [end(reader()), unable(100, &why), unable(0, &why)]);
    assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Out, why)]);
}

fn ended(why: &str) -> AgentEvent {
    AgentEvent::Ended { worker: reader(), why: why.to_owned() }
}

#[test]
fn a_worker_that_dies_during_a_load_beside_another_model_puts_the_place_off_and_strikes_no_form() {
    let mut rig = loading_beside_a_small_one();
    let why = "card 0 could not load it: it crashed: it is tried there again after 10 s";
    assert_eq!(rig.feed(ended("it crashed")), [end(reader()), unable(100, why), unable(0, why)]);
    rig.pass(Duration::from_secs(10));
    rig.tick();
    let again = [start(reader()), load_order(reader(), 2, &package(2, ModelKind::Reading))];
    assert_eq!(rig.ask(1, call(101, 8, Lane::Bulk, crops())), again);
}

fn struck_on_the_card(processor_free: u64) -> Rig {
    let reading = package(2, ModelKind::Reading);
    let mut rig = joined_with(vec![device(CARD, TOTAL, TOTAL), device(CPU, TOTAL, processor_free)], sized());
    rig.uses(1, 9, &package(1, ModelKind::Embedding));
    rig.uses(1, 8, &reading);
    let ordered = rig.ask(1, call(100, 8, Lane::Bulk, crops()));
    assert_eq!(ordered, [start(reader()), load_order(reader(), 2, &reading)]);
    assert_eq!(rig.news(reader(), out_of_memory()), [end(reader())]);
    rig
}

#[test]
fn a_model_struck_on_the_card_is_told_as_awaited_while_the_processor_lacks_the_memory_and_a_call_waits() {
    let mut rig = struck_on_the_card(LARGE + TOTAL / 10 - 1);
    assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Awaited, TIGHT.replace("0.0", "13.3"))]);
    rig.ask(1, EngineAsk::Withdraw { id: 100 });
    assert_eq!(nowhere_and_why(&mut rig), []);
}

#[test]
fn a_model_struck_on_the_card_is_loaded_on_the_processor_once_that_has_the_memory() {
    let mut rig = struck_on_the_card(0);
    rig.pass(Duration::from_secs(1));
    rig.read(vec![device(CARD, TOTAL, TOTAL), device(CPU, TOTAL, LARGE + TOTAL / 10)]);
    assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Awaited, NO_ROOM.to_owned())]);
    let on_processor = worker(ModelKind::Reading, CPU);
    let moved = [start(on_processor), load_order(on_processor, 2, &package(2, ModelKind::Reading))];
    assert_eq!(rig.tick(), signed(moved));
    assert_eq!(nowhere_and_why(&mut rig), []);
}

#[test]
fn a_model_that_left_the_processor_is_told_as_awaited_for_the_card_that_had_no_room_for_it() {
    let reading = package(2, ModelKind::Reading);
    let on_processor = worker(ModelKind::Reading, CPU);
    let mut rig = loading_beside_a_small_one();
    rig.news(reader(), out_of_memory());
    rig.read(vec![device(CARD, TOTAL, 0), device(CPU, TOTAL, TOTAL)]);
    rig.news(on_processor, loaded(2, &reading));
    rig.news(on_processor, answer(1));
    assert_eq!(whys(&mut rig).last(), Some(&format!("{NO_ROOM}; {CARD_LACKS}")));
    rig.read(vec![device(CARD, TOTAL, 0), device(CPU, TOTAL, 0)]);
    rig.news(on_processor, WorkerNews::Unloaded { model: 2 });
    assert_eq!(nowhere_and_why(&mut rig), []);
    assert_eq!(rig.ask(1, call(101, 8, Lane::Bulk, crops())), []);
    assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Awaited, NO_ROOM.to_owned())]);
}

#[test]
fn a_model_that_is_only_sought_and_was_struck_on_the_card_is_loaded_on_the_processor_after_a_long_plan_ended() {
    let mut rig = struck_on_the_card(0);
    rig.ask(1, EngineAsk::Works { busy: true });
    rig.ask(1, EngineAsk::Withdraw { id: 100 });
    rig.sought(1, &[8]);
    rig.ask(1, waits(9, 10_000_000));
    rig.news(embedder(), loaded(1, &package(1, ModelKind::Embedding)));
    rig.pass(Duration::from_secs(1));
    rig.read(vec![device(CARD, TOTAL, TOTAL - SMALL), device(CPU, TOTAL, TOTAL)]);
    rig.tick();
    rig.ask(1, waits(9, 0));
    let ticks = [(); 3].map(|()| {
        rig.pass(Duration::from_secs(1));
        rig.tick()
    });
    let load = load_order(worker(ModelKind::Reading, CPU), 2, &package(2, ModelKind::Reading));
    assert!(ticks.iter().any(|told| told.contains(&load)), "{ticks:?}");
}

#[test]
fn a_layout_model_struck_on_the_card_is_unable_where_the_processor_cannot_run_its_lines_model() {
    let pages = worker(ModelKind::Layout, CARD);
    let carded = Tariff(Box::new(|package, device| {
        if package.kind == ModelKind::Lines && device.place == CPU {
            return Err(Unfit::Config("no graph".to_owned()));
        }
        Ok(quoted(package, device, SMALL, LOAD))
    }));
    let mut rig = joined_with(vec![device(CARD, TOTAL, TOTAL), device(CPU, TOTAL, TOTAL)], carded);
    let beside = Some(package(3, ModelKind::Lines));
    rig.ask(1, EngineAsk::Uses { model: 8, package: package(2, ModelKind::Layout), beside });
    rig.ask(1, waits(8, 1_000));
    let unfit = Unfit::Config("no graph".to_owned());
    let why = format!("{NO_ROOM}; the processor cannot run its lines model: {unfit}");
    let struck = [end(pages), unable(100, &why), unable(0, &why)];
    assert_eq!(rig.ask(1, call(100, 8, Lane::Bulk, rows())), []);
    assert_eq!(rig.news(pages, out_of_memory()), struck);
    assert_eq!(rig.ask(1, call(101, 8, Lane::Bulk, rows())), [unable(101, &why)]);
    assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Out, why)]);
}

#[test]
fn a_model_refused_alone_while_another_program_held_much_of_the_card_is_tried_again_once_that_gave_it_back() {
    let reading = package(2, ModelKind::Reading);
    let mut rig = joined_with(vec![device(CARD, 2 * TOTAL, TOTAL + TOTAL / 4)], sized());
    rig.uses(1, 8, &reading);
    assert_eq!(rig.ask(1, call(100, 8, Lane::Bulk, crops())), [start(reader()), load_order(reader(), 1, &reading)]);
    let refused = WorkerNews::Failed { call: 0, model: 1, reason: "out of memory".to_owned() };
    assert_eq!(rig.news(reader(), refused), [end(reader())]);
    assert_eq!(nowhere_and_why(&mut rig).first().map(|(stands, _)| *stands), Some(HostingStands::Awaited));
    assert_eq!(rig.tick(), signed([]), "nothing was given back yet");
    rig.read(vec![device(CARD, 2 * TOTAL, 2 * TOTAL)]);
    assert!(rig.tick().contains(&load_order(reader(), 1, &reading)));
}
