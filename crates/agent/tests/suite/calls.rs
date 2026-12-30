use sift_proto::agent::AgentTold;
use sift_proto::asks::EngineAsk;
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};

use sift_agent::calls::{MOST_AN_ENGINE, MOST_IN_HAND, MOST_QUEUED};
use sift_agent::machine::MOST_ENGINES;
use sift_model::priced::{FormPriced, ModelPriced};

use crate::rig::{
    CARD, GIB, LOAD, Lane, MODEL_BYTES, Rig, Tariff, answer, answered, call, called, card_and_processor, crops, device,
    embedding_in, facts_told, form_on, joined_with, load_order, loaded, loaded_seating, order, package, quoted, rows,
    tariff, tell, worker,
};

fn text() -> sift_agent::known::WorkerKey {
    worker(ModelKind::Embedding, CARD)
}

#[test]
fn a_device_has_one_call_in_hand_and_the_next_goes_when_it_is_answered() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rows())), [called(text(), 1, 1, Lane::Bulk, rows())]);
    assert_eq!(rig.ask(1, call(101, 7, Lane::Bulk, rows())), []);
    assert_eq!(rig.news(text(), answer(1)), [answered(1, 100), called(text(), 2, 1, Lane::Bulk, rows())]);
    assert_eq!(rig.news(text(), answer(2)), [answered(1, 101)]);
}

#[test]
fn a_searchs_call_goes_before_the_bulk_calls_that_wait() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(1, call(101, 7, Lane::Bulk, rows()));
    rig.ask(1, call(102, 7, Lane::Bulk, rows()));
    assert_eq!(rig.ask(1, call(103, 7, Lane::Search, rows())), []);
    assert_eq!(rig.news(text(), answer(1)), [answered(1, 100), called(text(), 2, 1, Lane::Search, rows())]);
    assert_eq!(rig.news(text(), answer(2)), [answered(1, 103), called(text(), 3, 1, Lane::Bulk, rows())]);
}

#[test]
fn a_searchs_calls_keep_their_order_among_themselves() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(1, call(101, 7, Lane::Search, rows()));
    rig.ask(1, call(102, 7, Lane::Search, rows()));
    assert_eq!(rig.news(text(), answer(1)), [answered(1, 100), called(text(), 2, 1, Lane::Search, rows())]);
    assert_eq!(rig.news(text(), answer(2)), [answered(1, 101), called(text(), 3, 1, Lane::Search, rows())]);
    assert_eq!(rig.news(text(), answer(3)), [answered(1, 102)]);
}

#[test]
fn an_answer_goes_to_the_engine_that_asked_under_its_own_number() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.join(2);
    rig.uses(2, 3, &package(1, ModelKind::Embedding));
    rig.ask(2, call(100, 3, Lane::Bulk, rows()));
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    assert_eq!(rig.news(text(), answer(1)), [answered(2, 100), called(text(), 2, 1, Lane::Bulk, rows())]);
    assert_eq!(rig.news(text(), answer(2)), [answered(1, 100)]);
}

#[test]
fn an_answer_to_a_call_that_is_not_in_hand_is_ignored() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    assert_eq!(rig.news(text(), answer(9)), []);
}

#[test]
fn a_refused_call_is_told_and_the_device_takes_the_next() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(1, call(101, 7, Lane::Bulk, rows()));
    let refused = WorkerNews::Refused { call: 1, reason: "the row is too long".to_owned() };
    let told = tell(1, AgentTold::Refused { call: 100, reason: "the row is too long".to_owned() });
    assert_eq!(rig.news(text(), refused), [told, called(text(), 2, 1, Lane::Bulk, rows())]);
}

#[test]
fn a_withdrawn_call_that_waits_is_never_sent() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(1, call(101, 7, Lane::Bulk, rows()));
    assert_eq!(rig.ask(1, EngineAsk::Withdraw { id: 101 }), []);
    assert_eq!(rig.news(text(), answer(1)), [answered(1, 100)]);
}

#[test]
fn the_answer_of_a_withdrawn_call_in_hand_is_dropped_and_the_device_takes_the_next() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(1, call(101, 7, Lane::Bulk, rows()));
    assert_eq!(rig.ask(1, EngineAsk::Withdraw { id: 100 }), []);
    assert_eq!(rig.news(text(), answer(1)), [called(text(), 2, 1, Lane::Bulk, rows())]);
}

#[test]
fn a_withdrawal_takes_out_only_the_call_of_the_engine_that_asks() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.join(2);
    rig.uses(2, 3, &package(1, ModelKind::Embedding));
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(1, call(101, 7, Lane::Bulk, rows()));
    rig.ask(2, EngineAsk::Withdraw { id: 101 });
    assert_eq!(rig.news(text(), answer(1)), [answered(1, 100), called(text(), 2, 1, Lane::Bulk, rows())]);
}

#[test]
fn a_worker_that_asks_for_more_width_is_granted_none() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    let asked = WorkerNews::More { model: 1, bytes: 9 };
    assert_eq!(rig.news(text(), asked), [order(text(), WorkerOrder::Grant { model: 1, bytes: 0 })]);
}

#[test]
fn news_of_a_worker_that_the_agent_does_not_hold_is_ignored() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    assert_eq!(rig.news(worker(ModelKind::Reading, CARD), WorkerNews::More { model: 1, bytes: 9 }), []);
}

fn waiting_at_the_bound() -> Rig {
    let mut rig = joined_with(Vec::new(), tariff());
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    for id in 0..u64::try_from(MOST_AN_ENGINE).unwrap_or(0) {
        assert_eq!(rig.ask(1, call(id, 7, Lane::Bulk, rows())), []);
    }
    rig
}

#[test]
fn a_call_past_the_bound_of_calls_one_engine_may_have_waiting_is_answered_crowded() {
    let mut rig = waiting_at_the_bound();
    assert_eq!(rig.ask(1, call(9_999, 7, Lane::Bulk, rows())), [tell(1, AgentTold::Crowded { call: 9_999 })]);
    rig.join(2);
    rig.uses(2, 3, &package(1, ModelKind::Embedding));
    assert_eq!(rig.ask(2, call(1, 3, Lane::Bulk, rows())), []);
}

#[test]
fn a_call_withdrawn_frees_its_engines_place_among_the_waiting() {
    let mut rig = waiting_at_the_bound();
    rig.ask(1, EngineAsk::Withdraw { id: 0 });
    assert_eq!(rig.ask(1, call(9_999, 7, Lane::Bulk, rows())), []);
}

#[test]
fn every_engine_may_fill_its_share_of_the_calls_that_wait_in_all() {
    assert_eq!(MOST_QUEUED, MOST_AN_ENGINE.saturating_mul(MOST_ENGINES));
}

const MOST_ENGINES_ASKING: u32 = 40;

fn wide_pool(seats: u32) -> Tariff {
    Tariff(Box::new(move |package, device| {
        let form = FormPriced { form: form_on(device.place), size: seats, bytes: MODEL_BYTES, each: 1e-6 };
        Ok(ModelPriced { forms: vec![form], load: quoted(package, device, MODEL_BYTES, LOAD).load })
    }))
}

fn decoder_with_seats(seats: u32) -> Rig {
    let reading = package(1, ModelKind::Reading);
    let mut rig = joined_with(card_and_processor(), wide_pool(seats));
    rig.uses(1, 7, &reading);
    rig.sought(1, &[7]);
    rig.news(worker(ModelKind::Reading, CARD), loaded_seating(1, &reading, seats));
    rig
}

fn asking(engines: u32) -> Rig {
    let mut rig = decoder_with_seats(u32::try_from(MOST_IN_HAND).unwrap_or(0));
    for engine in 2..=engines {
        rig.join(engine);
        rig.uses(engine, 7, &package(1, ModelKind::Reading));
    }
    rig
}

#[test]
fn a_call_past_the_bound_on_calls_in_hand_waits_and_is_sent_once_one_landed() {
    let at = worker(ModelKind::Reading, CARD);
    let most = u64::try_from(MOST_IN_HAND).unwrap_or(0);
    let mut rig = asking(MOST_ENGINES_ASKING);
    for id in 1..=most {
        let engine = u32::try_from(id % u64::from(MOST_ENGINES_ASKING)).unwrap_or(0).saturating_add(1);
        assert_eq!(rig.ask(engine, call(id, 7, Lane::Bulk, crops())), [called(at, id, 1, Lane::Bulk, crops())]);
    }
    assert_eq!(rig.ask(1, call(9_999, 7, Lane::Bulk, crops())), []);
    let next = most.saturating_add(1);
    assert_eq!(rig.news(at, answer(1)), [answered(2, 1), called(at, next, 1, Lane::Bulk, crops())]);
}

#[test]
fn no_bulk_call_is_begun_on_a_device_while_a_search_waits_for_a_model_that_loads_there() {
    let ranking = package(2, ModelKind::Ranking);
    let mut rig = embedding_in(vec![device(CARD, 10 * GIB, 10 * GIB)], CARD);
    rig.uses(1, 8, &ranking);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(1, call(101, 7, Lane::Bulk, rows()));
    assert_eq!(rig.ask(1, call(200, 8, Lane::Search, rows())), [load_order(text(), 2, &ranking)]);
    assert_eq!(rig.news(text(), answer(1)), [answered(1, 100)]);
    let landed = rig.news(text(), loaded(2, &ranking));
    assert_eq!(landed, [facts_told(1, 8, &ranking, 2), called(text(), 2, 2, Lane::Search, rows())]);
    let after = rig.news(text(), answer(2));
    assert_eq!(after, [answered(1, 200), called(text(), 3, 1, Lane::Bulk, rows())]);
}
