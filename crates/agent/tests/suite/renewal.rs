use sift_agent::machine::{AgentEffect, AgentEvent};
use sift_proto::agent::{AgentTold, HostingStands};
use sift_proto::asks::EngineAsk;
use sift_proto::calls::CallWork;
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};

use crate::rig::{
    CARD, CPU, GIB, Lane, Rig, answer, call, card_and_processor, device, embedding_in, end, joined_with, load_order,
    loaded, order, package, pictures, processor_only, rows, signed, start, tariff, waits, worker,
};

const UNSOUND: &str = "an engine found its answers unsound, so it is loaded anew";
const SECOND_CARD: sift_plan::hosting::DevicePlace = sift_plan::hosting::DevicePlace::Card(1);

fn renew(rig: &mut Rig, number: u32) -> Vec<AgentEffect> {
    rig.ask(1, EngineAsk::Renew { model: number })
}

pub(crate) fn hostings(rig: &mut Rig) -> Vec<(HostingStands, String)> {
    let told = rig.ask(1, EngineAsk::Status);
    told.iter()
        .filter_map(|effect| {
            if let AgentEffect::Tell { told: AgentTold::State(state), .. } = effect {
                Some(state.hostings.iter().map(|one| (one.stands, one.why.clone())).collect::<Vec<_>>())
            } else {
                None
            }
        })
        .flatten()
        .collect()
}

const fn unload(at: sift_agent::known::WorkerKey, model: u32) -> AgentEffect {
    order(at, WorkerOrder::Unload { model })
}

fn in_on_two_cards() -> Rig {
    let text = package(1, ModelKind::Embedding);
    let two = vec![device(CARD, 10 * GIB, 10 * GIB), device(SECOND_CARD, 10 * GIB, 10 * GIB)];
    let mut rig = joined_with(two, tariff());
    rig.uses(1, 7, &text);
    rig.ask(1, waits(7, 1_000_000_000));
    rig.tick();
    for place in [CARD, SECOND_CARD] {
        rig.news(worker(ModelKind::Embedding, place), loaded(1, &text));
    }
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(1, call(101, 7, Lane::Bulk, rows()));
    rig.news(worker(ModelKind::Embedding, CARD), answer(1));
    rig.news(worker(ModelKind::Embedding, SECOND_CARD), answer(2));
    rig
}

fn calls_ahead(told: &[AgentEffect]) -> Vec<u32> {
    let ahead = |effect: &AgentEffect| {
        if let AgentEffect::Tell { told: AgentTold::Facts { ahead, .. }, .. } = effect { Some(*ahead) } else { None }
    };
    told.iter().filter_map(ahead).collect()
}

#[test]
fn an_engine_is_told_two_calls_ahead_for_each_device_that_holds_the_model() {
    let text = package(1, ModelKind::Embedding);
    let two = vec![device(CARD, 10 * GIB, 10 * GIB), device(SECOND_CARD, 10 * GIB, 10 * GIB)];
    let mut rig = joined_with(two, tariff());
    rig.uses(1, 7, &text);
    rig.ask(1, waits(7, 1_000_000_000));
    rig.tick();
    let first = rig.news(worker(ModelKind::Embedding, CARD), loaded(1, &text));
    let second = rig.news(worker(ModelKind::Embedding, SECOND_CARD), loaded(1, &text));
    assert_eq!((calls_ahead(&first), calls_ahead(&second)), (vec![2], vec![4]));
}

#[test]
fn an_engine_is_told_the_facts_anew_when_one_of_two_copies_has_left() {
    let mut rig = in_on_two_cards();
    let left = rig.news(worker(ModelKind::Embedding, SECOND_CARD), WorkerNews::Unloaded { model: 1 });
    assert_eq!(calls_ahead(&left), [2]);
}

#[test]
fn a_model_on_the_processor_leaves_for_a_card_that_comes_and_the_status_says_that_a_card_serves_it() {
    let text = package(1, ModelKind::Embedding);
    let mut rig = joined_with(processor_only(), tariff());
    rig.uses(1, 7, &text);
    rig.ask(1, waits(7, 1_000_000_000));
    rig.tick();
    rig.news(worker(ModelKind::Embedding, CPU), loaded(1, &text));
    rig.read(card_and_processor());
    rig.tick();
    let landed = rig.news(worker(ModelKind::Embedding, CARD), loaded(1, &text));
    let ordered: Vec<&AgentEffect> = landed.iter().filter(|told| matches!(told, AgentEffect::Order { .. })).collect();
    assert_eq!(ordered, [&unload(worker(ModelKind::Embedding, CPU), 1)]);
    assert_eq!(calls_ahead(&landed), [2], "the copy on the processor is about to leave and takes no call");
    let served = (HostingStands::In, "work waits for it".to_owned());
    assert_eq!(hostings(&mut rig), [served, (HostingStands::Leaving, "a card serves it".to_owned())]);
}

#[test]
fn a_model_found_unsound_is_unloaded_from_every_device_it_is_in_on() {
    let mut rig = in_on_two_cards();
    let [first, second] = [CARD, SECOND_CARD].map(|place| worker(ModelKind::Embedding, place));
    assert_eq!(renew(&mut rig, 7), [unload(first, 1), unload(second, 1)]);
    let leaving = (HostingStands::Leaving, UNSOUND.to_owned());
    assert_eq!(hostings(&mut rig), [leaving.clone(), leaving]);
    assert_eq!(renew(&mut rig, 7), []);
}

#[test]
fn an_unsound_layout_model_is_unloaded_after_its_lines_model() {
    let (layout, lines) = (package(1, ModelKind::Layout), package(2, ModelKind::Lines));
    let at = worker(ModelKind::Layout, CARD);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.ask(1, EngineAsk::Uses { model: 7, package: layout.clone(), beside: Some(lines.clone()) });
    rig.sought(1, &[7]);
    rig.news(at, loaded(1, &lines));
    rig.news(at, loaded(2, &layout));
    rig.ask(1, call(100, 7, Lane::Bulk, CallWork::Outline { pages: pictures(), lines: None }));
    rig.news(at, answer(1));
    assert_eq!(renew(&mut rig, 7), [unload(at, 1), unload(at, 2)]);
}

#[test]
fn a_model_that_is_still_loading_or_out_gets_no_order_to_leave() {
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    assert_eq!(renew(&mut rig, 7), []);
    rig.sought(1, &[7]);
    assert_eq!(renew(&mut rig, 7), []);
}

#[test]
fn a_renewal_of_a_number_the_engine_does_not_use_changes_nothing() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    let before = hostings(&mut rig);
    assert_eq!(renew(&mut rig, 9), []);
    assert_eq!(rig.tick(), signed([]));
    assert_eq!(hostings(&mut rig), before);
}

#[test]
fn a_renewed_model_is_loaded_anew_once_it_has_left_and_work_waits() {
    let text = package(1, ModelKind::Embedding);
    let at = worker(ModelKind::Embedding, CARD);
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.news(at, answer(1));
    rig.ask(1, waits(7, 1_000));
    renew(&mut rig, 7);
    let effects = rig.feed(AgentEvent::News { worker: at, news: WorkerNews::Unloaded { model: 1 } });
    assert_eq!(effects, [end(at), start(at), load_order(at, 1, &text)]);
}

#[test]
fn a_model_that_stands_on_the_processor_is_not_signed_as_loading_while_a_card_loads_it_too() {
    let text = package(1, ModelKind::Embedding);
    let mut rig = joined_with(processor_only(), tariff());
    rig.uses(1, 7, &text);
    rig.ask(1, waits(7, 1_000_000_000));
    rig.tick();
    rig.news(worker(ModelKind::Embedding, CPU), loaded(1, &text));
    rig.read(card_and_processor());
    rig.tick();
    let signed = |effect: AgentEffect| {
        if let AgentEffect::Tell { told: AgentTold::Sign(sign), .. } = effect { Some(sign.loading) } else { None }
    };
    let loading: Vec<_> = rig.tick().into_iter().filter_map(signed).collect();
    let stands: Vec<HostingStands> = hostings(&mut rig).into_iter().map(|told| told.0).collect();
    assert_eq!((stands, loading), (vec![HostingStands::Loading, HostingStands::In], vec![Vec::new()]));
}
