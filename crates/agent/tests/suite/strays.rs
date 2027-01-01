use sift_agent::known::{DeviceRead, WorkerKey};
use sift_agent::machine::{AgentEffect, AgentEvent, MOST_ENGINES};
use sift_model::unfit::Unfit;
use sift_proto::agent::{AgentTold, HostingStands, HostingTold};
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::calls::CallWork;
use sift_proto::worker::{ModelKind, VERSION, WorkerNews, WorkerOrder};

use crate::rig::{
    CARD, CPU, GIB, LOAD, Lane, MODEL_BYTES, Rig, SEATS, Tariff, answer, answered, call, called, card_and_processor,
    crops, device, embedding_in, end, facts_told, joined_with, load_order, loaded, order, package, pictures,
    processor_only, quoted, rows, tariff, tell, waits, worker,
};

const UNABLE: &str = "the model cannot be loaded on any device of this agent";

fn rowed() -> WorkerKey {
    worker(ModelKind::Embedding, CARD)
}

fn pages() -> WorkerKey {
    worker(ModelKind::Layout, CARD)
}

fn reader() -> WorkerKey {
    worker(ModelKind::Reading, CARD)
}

const fn unload(at: WorkerKey, model: u32) -> AgentEffect {
    order(at, WorkerOrder::Unload { model })
}

fn hostings(rig: &mut Rig) -> Vec<HostingTold> {
    let told = rig.ask(1, EngineAsk::Status);
    let states = told.into_iter().filter_map(|effect| {
        if let AgentEffect::Tell { told: AgentTold::State(state), .. } = effect { Some(state.hostings) } else { None }
    });
    states.flatten().collect()
}

fn unfit() -> Unfit {
    Unfit::Config("no processor graph".to_owned())
}

fn card_only() -> Tariff {
    Tariff(Box::new(
        |package, device| {
            if device.place == CPU { Err(unfit()) } else { Ok(quoted(package, device, MODEL_BYTES, LOAD)) }
        },
    ))
}

#[test]
fn a_model_that_one_device_refused_and_another_does_not_fit_is_told_with_both_reasons() {
    let mut rig = joined_with(card_and_processor(), card_only());
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    rig.sought(1, &[7]);
    let refused = WorkerNews::Failed { call: 0, model: 1, reason: "out of memory".to_owned() };
    let why = format!("card 0 could not load it: out of memory; {}", unfit());
    let unable = tell(1, AgentTold::Unable { call: 0, model: 7, reason: format!("{UNABLE}: {why}") });
    assert_eq!(rig.news(rowed(), refused), [end(rowed()), unable]);
    let told: Vec<_> = hostings(&mut rig).into_iter().map(|hosting| (hosting.stands, hosting.why)).collect();
    assert_eq!(told, [(HostingStands::Out, why)]);
}

#[test]
fn the_calls_that_wait_for_a_model_that_only_a_departed_device_could_hold_are_answered_unable() {
    let full = card_and_processor().into_iter().map(|read| DeviceRead { free: 0, ..read }).collect();
    let mut rig = joined_with(full, card_only());
    rig.join(2);
    for (engine, number, id) in [(1, 7, 100), (2, 3, 200)] {
        rig.uses(engine, number, &package(1, ModelKind::Embedding));
        assert_eq!(rig.ask(engine, call(id, number, Lane::Bulk, rows())), []);
    }
    let reason = format!("{UNABLE}: {}", unfit());
    let unable = |engine, id, model| tell(engine, AgentTold::Unable { call: id, model, reason: reason.clone() });
    let told = [unable(1, 100, 7), unable(2, 200, 3), unable(1, 0, 7), unable(2, 0, 3)];
    assert_eq!(rig.read(processor_only()), told);
}

fn layout_with(rig: &mut Rig, number: u32, packages: [&PackageAt; 2]) -> Vec<AgentEffect> {
    let [layout, lines] = packages.map(Clone::clone);
    rig.ask(1, EngineAsk::Uses { model: number, package: layout, beside: Some(lines) })
}

#[test]
fn a_lines_model_that_lands_completes_only_the_layout_model_it_belongs_to() {
    let [first, second] = [1, 2].map(|number| package(number, ModelKind::Layout));
    let [own, other] = [8, 9].map(|number| package(number, ModelKind::Lines));
    let mut rig = joined_with(card_and_processor(), tariff());
    layout_with(&mut rig, 7, [&first, &own]);
    layout_with(&mut rig, 8, [&second, &other]);
    rig.sought(1, &[7]);
    rig.sought(1, &[8]);
    assert_eq!(rig.news(pages(), loaded(2, &first)), []);
    assert_eq!(rig.news(pages(), loaded(4, &second)), []);
    assert_eq!(rig.news(pages(), loaded(1, &own)), [facts_told(1, 7, &first, 2 * SEATS)]);
    assert_eq!(rig.news(pages(), loaded(3, &other)), [facts_told(1, 8, &second, 2 * SEATS)]);
}

#[test]
fn a_layout_model_whose_lines_model_fits_no_device_is_told_unable_and_never_loaded() {
    let tariff = Tariff(Box::new(|package, device| {
        if package.kind == ModelKind::Lines { Err(unfit()) } else { Ok(quoted(package, device, MODEL_BYTES, LOAD)) }
    }));
    let mut rig = joined_with(card_and_processor(), tariff);
    let told = layout_with(&mut rig, 7, [&package(1, ModelKind::Layout), &package(2, ModelKind::Lines)]);
    let reason = format!("{UNABLE}: {}", unfit());
    assert_eq!(told, [tell(1, AgentTold::Unable { call: 0, model: 7, reason })]);
    assert_eq!(rig.sought(1, &[7]), []);
    assert_eq!(rig.ask(1, waits(7, 1_000)), []);
}

#[test]
fn a_worker_ends_with_the_layout_model_and_not_with_its_lines_model() {
    let (layout, lines) = (package(1, ModelKind::Layout), package(2, ModelKind::Lines));
    let mut rig = joined_with(card_and_processor(), tariff());
    layout_with(&mut rig, 7, [&layout, &lines]);
    rig.sought(1, &[7]);
    rig.news(pages(), loaded(1, &lines));
    rig.news(pages(), loaded(2, &layout));
    rig.ask(1, call(100, 7, Lane::Bulk, CallWork::Outline { pages: pictures(), lines: None }));
    rig.news(pages(), answer(1));
    assert_eq!(rig.ask(1, EngineAsk::Renew { model: 7 }), [unload(pages(), 1), unload(pages(), 2)]);
    assert_eq!(rig.news(pages(), WorkerNews::Unloaded { model: 1 }), []);
    assert_eq!(rig.news(pages(), WorkerNews::Unloaded { model: 2 }), [end(pages())]);
}

fn visited(rig: &mut Rig, engine: u32) {
    rig.join(engine);
    rig.uses(engine, 3, &package(1, ModelKind::Embedding));
    let sent = rig.ask(engine, call(u64::from(engine), 3, Lane::Bulk, rows()));
    assert_eq!(sent.len(), 1, "{sent:?}");
}

fn most_engines() -> u32 {
    u32::try_from(MOST_ENGINES).unwrap_or(0)
}

fn assert_a_served_engine_renews(rig: &mut Rig, engine: u32, agent: u64) {
    assert_eq!(rig.news(rowed(), answer(agent)), [answered(engine, u64::from(engine))]);
    assert_eq!(rig.ask(engine, EngineAsk::Renew { model: 3 }), [unload(rowed(), 1)]);
}

#[test]
fn engines_that_were_answered_and_left_do_not_take_the_place_of_a_later_one_that_renews() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    let last = most_engines().saturating_add(2);
    for engine in 2..last {
        visited(&mut rig, engine);
        assert_eq!(rig.news(rowed(), answer(u64::from(engine) - 1)), [answered(engine, u64::from(engine))]);
        rig.feed(AgentEvent::Left { engine });
    }
    visited(&mut rig, last);
    assert_a_served_engine_renews(&mut rig, last, u64::from(last) - 1);
}

#[test]
fn engines_that_left_with_a_call_in_hand_do_not_take_the_place_of_a_later_one_that_renews() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    let last = most_engines().saturating_add(2);
    for engine in 2..last {
        visited(&mut rig, engine);
        rig.feed(AgentEvent::Left { engine });
        assert_eq!(rig.news(rowed(), answer(u64::from(engine) - 1)), []);
    }
    visited(&mut rig, last);
    assert_a_served_engine_renews(&mut rig, last, u64::from(last) - 1);
}

#[test]
fn every_engine_that_the_agent_seats_may_renew_a_model_that_answered_it() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    assert_eq!(rig.ask(1, call(1, 7, Lane::Bulk, rows())).len(), 1);
    assert_eq!(rig.news(rowed(), answer(1)), [answered(1, 1)]);
    let last = most_engines();
    for engine in 2..=last {
        visited(&mut rig, engine);
        assert_eq!(rig.news(rowed(), answer(u64::from(engine))), [answered(engine, u64::from(engine))]);
    }
    assert_eq!(rig.ask(last, call(u64::from(last), 3, Lane::Bulk, rows())).len(), 1);
    assert_a_served_engine_renews(&mut rig, last, u64::from(last).saturating_add(1));
}

#[test]
fn a_model_that_was_told_to_leave_stays_leaving_though_its_worker_says_it_is_loaded() {
    let text = package(1, ModelKind::Embedding);
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.news(rowed(), answer(1));
    assert_eq!(rig.ask(1, EngineAsk::Renew { model: 7 }), [unload(rowed(), 1)]);
    assert_eq!(rig.news(rowed(), loaded(1, &text)), []);
    assert_eq!(rig.ask(1, call(101, 7, Lane::Bulk, rows())), []);
    let stands: Vec<_> = hostings(&mut rig).into_iter().map(|hosting| hosting.stands).collect();
    assert_eq!(stands, [HostingStands::Leaving]);
}

fn two_readers_and_a_crop_of_the_first() -> Rig {
    let mut rig = joined_with(vec![device(CARD, 10 * GIB, 10 * GIB)], tariff());
    for number in [1, 2] {
        let reading = package(number, ModelKind::Reading);
        rig.uses(1, u32::from(number) + 6, &reading);
        rig.sought(1, &[u32::from(number) + 6]);
        rig.news(reader(), loaded(u32::from(number), &reading));
    }
    rig.ask(1, call(99, 7, Lane::Bulk, crops()));
    rig.news(reader(), answer(1));
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, crops())), [called(reader(), 2, 1, Lane::Bulk, crops())]);
    assert_eq!(rig.news(reader(), WorkerNews::Unloaded { model: 1 }), []);
    rig
}

#[test]
fn an_answer_that_lands_after_its_model_was_said_to_be_out_is_still_told() {
    let mut rig = two_readers_and_a_crop_of_the_first();
    assert_eq!(rig.news(reader(), answer(2)), [answered(1, 100)]);
}

#[test]
fn a_crop_refused_after_its_model_was_said_to_be_out_is_read_once_the_model_is_back() {
    let reading = package(1, ModelKind::Reading);
    let mut rig = two_readers_and_a_crop_of_the_first();
    let refused = WorkerNews::Refused { call: 2, reason: "no such model".to_owned() };
    assert_eq!(rig.news(reader(), refused), [load_order(reader(), 1, &reading)]);
    let back = rig.news(reader(), loaded(1, &reading));
    assert_eq!(back, [facts_told(1, 7, &reading, 8), called(reader(), 3, 1, Lane::Bulk, crops())]);
}

#[test]
fn the_refusal_of_a_withdrawn_call_is_told_to_nobody_and_frees_the_device() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(1, call(101, 7, Lane::Bulk, rows()));
    rig.ask(1, EngineAsk::Withdraw { id: 100 });
    let refused = WorkerNews::Refused { call: 1, reason: "too long".to_owned() };
    assert_eq!(rig.news(rowed(), refused), [called(rowed(), 2, 1, Lane::Bulk, rows())]);
}

#[test]
fn a_joined_engine_that_greets_again_changes_nothing() {
    let mut rig = joined_with(card_and_processor(), tariff());
    let greeting = EngineAsk::Join { version: VERSION, token: "amber".to_owned(), engine: "again".to_owned() };
    assert_eq!(rig.ask(1, greeting), []);
    assert_eq!(hostings(&mut rig), []);
}

#[test]
fn status_tells_that_a_model_leaves_for_the_work_of_another() {
    let sized = Tariff(Box::new(|package, device| Ok(quoted(package, device, 600, LOAD))));
    let card = |free| vec![device(CARD, 1_000, free)];
    let mut rig = joined_with(card(1_000), sized);
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    rig.uses(1, 8, &package(2, ModelKind::Ranking));
    rig.ask(1, waits(7, 1_000_000));
    rig.news(rowed(), loaded(1, &package(1, ModelKind::Embedding)));
    rig.read(card(400));
    assert_eq!(rig.sought(1, &[8]), [unload(rowed(), 1)]);
    let told: Vec<_> = hostings(&mut rig).into_iter().map(|hosting| (hosting.stands, hosting.why)).collect();
    let leaves = (HostingStands::Leaving, "another model's work is worth more of the memory".to_owned());
    assert_eq!(told, [leaves, (HostingStands::Awaited, "it is loaded as soon as its turn comes".to_owned())]);
}
