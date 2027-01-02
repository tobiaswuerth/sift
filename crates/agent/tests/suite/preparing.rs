use std::time::Duration;

use sift_agent::known::WorkerKey;
use sift_agent::machine::AgentEffect;
use sift_model::priced::{FormPriced, ModelPriced};
use sift_proto::agent::{AgentTold, HostingStands};
use sift_proto::asks::EngineAsk;
use sift_proto::worker::{LoadAt, ModelKind, WorkerNews, WorkerSign};

use crate::floats::{engine, on_card, prepared};
use crate::nowhere::SECOND_CARD;
use crate::rig::{
    CARD, GIB, LOAD, Lane, MODEL_BYTES, Rig, Tariff, answered, call, called, card_and_processor, device, form_on,
    form_priced, joined_with, loaded, package, quoted, rows, tell, waits, worker,
};

const PREPARED: &str = "it is being prepared for this device, which takes about 43 s and is done once";
const PREPARED_SOON: &str = "it is being prepared for this device, which takes about 1 s and is done once";
const PREPARED_ANEW: &str = "it is being prepared for this device, which is done once";
const PREPARING: Duration = Duration::from_millis(43_300);
const THEN: &str = "; until then the search goes by its words alone";

fn at(kind: ModelKind) -> WorkerKey {
    worker(kind, CARD)
}

fn prepares(rig: &mut Rig, kind: ModelKind, [step, steps]: [u32; 2]) -> Vec<AgentEffect> {
    let loading = vec![LoadAt { model: 1, step, steps, prepares: true }];
    rig.news(at(kind), WorkerNews::Sign(WorkerSign { loading, running: Vec::new() }))
}

fn hosted(effect: &AgentEffect) -> Vec<(HostingStands, &str)> {
    let AgentEffect::Tell { told: AgentTold::State(state), .. } = effect else { return Vec::new() };
    state.hostings.iter().map(|hosting| (hosting.stands, hosting.why.as_str())).collect()
}

fn begun(kind: ModelKind) -> Rig {
    begun_with(kind, PREPARING)
}

fn begun_with(kind: ModelKind, preparing: Duration) -> Rig {
    let mut rig = joined_with(card_and_processor(), first_prepared(preparing));
    rig.uses(1, 7, &package(1, kind));
    rig.sought(1, &[7]);
    rig
}

fn first_prepared(preparing: Duration) -> Tariff {
    Tariff(Box::new(move |package, device| {
        let whole = quoted(package, device, MODEL_BYTES, LOAD);
        let forms = whole.forms.into_iter().map(|form| FormPriced { preparing, ..form }).collect();
        Ok(ModelPriced { forms, ..whole })
    }))
}

fn put_off(call: u64, why: &str) -> AgentEffect {
    tell(1, AgentTold::NotNow { call, reason: format!("{why}{THEN}") })
}

#[test]
fn a_search_goes_by_its_words_while_its_model_is_prepared_and_is_answered_by_it_once_it_is_loaded() {
    let mut rig = begun(ModelKind::Embedding);
    assert_eq!(rig.ask(1, call(200, 7, Lane::Search, rows())), []);
    assert_eq!(prepares(&mut rig, ModelKind::Embedding, [0, 0]), [put_off(200, PREPARED)]);
    prepares(&mut rig, ModelKind::Embedding, [40, 160]);
    assert_eq!(rig.ask(1, call(201, 7, Lane::Search, rows())), [put_off(201, &format!("{PREPARED}: 25 % is done"))]);
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rows())), []);
    let landed = rig.news(at(ModelKind::Embedding), loaded(1, &package(1, ModelKind::Embedding)));
    assert!(landed.contains(&called(at(ModelKind::Embedding), 1, 1, Lane::Bulk, rows())), "{landed:?}");
    assert_eq!(rig.ask(1, call(202, 7, Lane::Search, rows())), []);
    let after = rig.news(at(ModelKind::Embedding), crate::rig::answer(1));
    assert_eq!(after, [answered(1, 100), called(at(ModelKind::Embedding), 2, 1, Lane::Search, rows())]);
}

#[test]
fn a_status_says_that_a_model_is_prepared_how_long_that_takes_and_how_far_it_is() {
    for (kind, preparing, said) in [
        (ModelKind::Embedding, PREPARING, format!("{PREPARED}: 12 % is done")),
        (ModelKind::Reading, PREPARING, format!("{PREPARED}: 12 % is done")),
        (ModelKind::Reading, Duration::from_millis(300), format!("{PREPARED_SOON}: 12 % is done")),
        (ModelKind::Reading, Duration::ZERO, format!("{PREPARED_ANEW}: 12 % is done")),
    ] {
        let mut rig = begun_with(kind, preparing);
        prepares(&mut rig, kind, [20, 160]);
        let told = rig.ask(1, EngineAsk::Status);
        let whys: Vec<(HostingStands, &str)> = told.iter().flat_map(hosted).collect();
        assert_eq!(whys, [(HostingStands::Loading, said.as_str())]);
    }
}

fn being_prepared() -> WorkerNews {
    let loading = vec![LoadAt { model: 1, step: 0, steps: 0, prepares: true }];
    WorkerNews::Sign(WorkerSign { loading, running: Vec::new() })
}

fn on_two_cards() -> Rig {
    let two = vec![device(CARD, 10 * GIB, 10 * GIB), device(SECOND_CARD, 10 * GIB, 10 * GIB)];
    let mut rig = joined_with(two, first_prepared(PREPARING));
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    rig.ask(1, waits(7, 1_000_000_000));
    rig.tick();
    rig
}

fn usual(effects: Vec<AgentEffect>) -> Vec<u64> {
    let signed = |effect: AgentEffect| {
        if let AgentEffect::Tell { told: AgentTold::Sign(sign), .. } = effect { sign.loading } else { Vec::new() }
    };
    effects.into_iter().flat_map(signed).map(|load| load.usual_ms).collect()
}

fn preparing_of_two(of_layout: Duration, of_lines: Duration) -> Tariff {
    Tariff(Box::new(move |package, device| {
        let preparing = if package.kind == ModelKind::Lines { of_lines } else { of_layout };
        let form = FormPriced { preparing, ..form_priced(form_on(device.place), 1) };
        Ok(ModelPriced { forms: vec![form], withheld: None })
    }))
}

#[test]
fn a_layout_model_waits_for_the_preparing_of_its_lines_model_too_and_for_neither_once_both_have_landed() {
    let [lines, layout] = [package(1, ModelKind::Lines), package(2, ModelKind::Layout)];
    let none = Duration::ZERO;
    for (of_layout, of_lines, first) in
        [(PREPARING, PREPARING, 86_602), (none, PREPARING, 43_302), (PREPARING, none, 43_302), (none, none, 2)]
    {
        let devices = vec![device(CARD, 10 * GIB, 10 * GIB)];
        let mut rig = joined_with(devices, preparing_of_two(of_layout, of_lines));
        rig.ask(1, EngineAsk::Uses { model: 7, package: layout.clone(), beside: Some(lines.clone()) });
        rig.sought(1, &[7]);
        assert_eq!(usual(rig.tick()), [first]);
        prepares(&mut rig, ModelKind::Layout, [0, 0]);
        for (model, one) in [(1, &lines), (2, &layout)] {
            rig.news(at(ModelKind::Layout), loaded(model, one));
        }
        for model in [1, 2] {
            rig.news(at(ModelKind::Layout), WorkerNews::Unloaded { model });
        }
        rig.sought(1, &[7]);
        assert_eq!(usual(rig.tick()), [2]);
    }
}

#[test]
fn an_engine_that_landed_leaves_the_form_of_the_provider_to_be_prepared() {
    for (kind, size) in [(ModelKind::Embedding, 16), (ModelKind::Reading, 8)] {
        let (model, on_engine) = (package(1, kind), on_card(kind, &engine()));
        let tariff = Tariff(Box::new(move |_package, _device| {
            let provider = FormPriced { preparing: PREPARING, ..form_priced(prepared(), size) };
            Ok(ModelPriced { forms: vec![form_priced(engine(), 8), provider], withheld: None })
        }));
        let mut rig = joined_with(vec![device(CARD, 10 * GIB, 10 * GIB)], tariff);
        rig.uses(1, 7, &model);
        rig.sought(1, &[7]);
        assert_eq!(usual(rig.tick()), [1]);
        rig.news(on_engine, loaded(1, &model));
        rig.news(on_engine, WorkerNews::Unloaded { model: 1 });
        rig.sought(1, &[7]);
        rig.tick();
        rig.news(on_engine, WorkerNews::Failed { call: 0, model: 1, reason: "no library".to_owned() });
        assert_eq!(usual(rig.tick()), [43_300], "{kind:?}");
    }
}

#[test]
fn a_load_that_prepares_is_signed_with_the_time_that_takes_and_the_next_load_with_its_own() {
    let text = package(1, ModelKind::Embedding);
    let mut rig = begun(ModelKind::Embedding);
    assert_eq!(usual(rig.tick()), [43_301]);
    prepares(&mut rig, ModelKind::Embedding, [0, 0]);
    rig.news(at(ModelKind::Embedding), loaded(1, &text));
    rig.news(at(ModelKind::Embedding), WorkerNews::Unloaded { model: 1 });
    rig.sought(1, &[7]);
    rig.tick();
    assert_eq!(usual(rig.tick()), [1]);
}

#[test]
fn a_search_waits_for_the_copy_that_serves_it_while_another_is_prepared() {
    let mut rig = on_two_cards();
    rig.news(at(ModelKind::Embedding), loaded(1, &package(1, ModelKind::Embedding)));
    rig.news(worker(ModelKind::Embedding, SECOND_CARD), being_prepared());
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    assert_eq!(rig.ask(1, call(200, 7, Lane::Search, rows())), []);
}

#[test]
fn a_search_does_not_wait_for_a_copy_that_leaves_while_another_is_prepared() {
    let second = worker(ModelKind::Embedding, SECOND_CARD);
    let mut rig = on_two_cards();
    for (place, id) in [(CARD, 1), (SECOND_CARD, 2)] {
        let there = worker(ModelKind::Embedding, place);
        rig.news(there, loaded(1, &package(1, ModelKind::Embedding)));
        let sent = rig.ask(1, call(100 + id, 7, Lane::Bulk, rows()));
        assert_eq!(sent, [called(there, id, 1, Lane::Bulk, rows())]);
    }
    rig.news(worker(ModelKind::Embedding, CARD), crate::rig::answer(1));
    rig.news(second, crate::rig::answer(2));
    rig.ask(1, EngineAsk::Renew { model: 7 });
    rig.news(second, WorkerNews::Unloaded { model: 1 });
    rig.ask(1, call(201, 7, Lane::Search, rows()));
    let told = rig.news(second, being_prepared());
    assert_eq!(told, [put_off(201, PREPARED_ANEW)]);
}

#[test]
fn a_search_waits_for_a_copy_that_only_loads_and_goes_by_its_words_once_every_copy_is_prepared() {
    let mut rig = on_two_cards();
    prepares(&mut rig, ModelKind::Embedding, [0, 0]);
    assert_eq!(rig.ask(1, call(200, 7, Lane::Search, rows())), []);
    assert_eq!(rig.news(worker(ModelKind::Embedding, SECOND_CARD), being_prepared()), [put_off(200, PREPARED)]);
}
