use std::time::Duration;

use sift_agent::machine::AgentEvent;
use sift_proto::asks::EngineAsk;
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};

use crate::rig::{
    CARD, Lane, Rig, answer, call, card_and_processor, embedding_in, end, joined_with, loaded, order, package, rows,
    signed, tariff, waits, worker,
};

fn text() -> sift_agent::known::WorkerKey {
    worker(ModelKind::Embedding, CARD)
}

fn unload() -> sift_agent::machine::AgentEffect {
    order(text(), WorkerOrder::Unload { model: 1 })
}

fn rested(rig: &mut Rig) -> Vec<sift_agent::machine::AgentEffect> {
    rig.ask(1, EngineAsk::Works { busy: false });
    rig.tick()
}

fn loaded_for_work() -> Rig {
    let embedding = package(1, ModelKind::Embedding);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &embedding);
    rig.ask(1, waits(7, 1_000));
    rig.tick();
    rig.news(text(), loaded(1, &embedding));
    rig
}

#[test]
fn a_model_that_nothing_waits_for_is_unloaded_and_its_empty_worker_is_ended() {
    let mut rig = loaded_for_work();
    rig.ask(1, waits(7, 0));
    assert_eq!(rig.tick(), signed([unload()]));
    assert_eq!(rig.news(text(), WorkerNews::Unloaded { model: 1 }), [end(text())]);
    assert!(!rig.machine.idle());
    rig.feed(AgentEvent::Left { engine: 1 });
    assert!(rig.machine.idle());
}

#[test]
fn an_idle_model_stays_while_an_engine_says_it_works() {
    let mut rig = loaded_for_work();
    rig.ask(1, EngineAsk::Works { busy: true });
    rig.ask(1, waits(7, 0));
    assert_eq!(rig.tick(), signed([]));
    assert_eq!(rested(&mut rig), signed([unload()]));
}

#[test]
fn a_worker_that_still_holds_another_model_is_not_ended() {
    let ranking = package(2, ModelKind::Ranking);
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.uses(1, 8, &ranking);
    rig.sought(1, &[8]);
    rig.news(text(), loaded(2, &ranking));
    rig.pass(Duration::from_mins(3));
    rig.sought(1, &[8]);
    rig.pass(Duration::from_mins(3));
    assert_eq!(rested(&mut rig), signed([unload()]));
    assert_eq!(rig.news(text(), WorkerNews::Unloaded { model: 1 }), []);
}

#[test]
fn a_model_a_search_asked_for_is_kept_for_five_minutes_and_no_longer() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.pass(Duration::from_secs(299));
    assert_eq!(rested(&mut rig), signed([]));
    rig.pass(Duration::from_secs(2));
    assert_eq!(rested(&mut rig), signed([unload()]));
}

#[test]
fn a_searchs_calls_are_not_counted_as_new_searches() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    let calls = u64::try_from(sift_plan::stay::MOST_GAPS).unwrap_or(0) + 6;
    for id in 0..calls {
        rig.pass(Duration::from_millis(2));
        rig.ask(1, call(100 + id, 7, Lane::Search, rows()));
        rig.news(text(), answer(1 + id));
    }
    rig.pass(Duration::from_mins(4));
    assert_eq!(rested(&mut rig), signed([]));
}

#[test]
fn a_pause_after_many_quick_searches_does_not_put_their_model_out_before_five_minutes() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    for _ in 0..=sift_plan::stay::MOST_GAPS {
        rig.pass(Duration::from_millis(60));
        rig.sought(1, &[7]);
    }
    rig.pass(Duration::from_secs(3));
    assert_eq!(rested(&mut rig), signed([]));
    rig.pass(Duration::from_secs(296));
    assert_eq!(rested(&mut rig), signed([]));
    rig.pass(Duration::from_secs(2));
    assert_eq!(rested(&mut rig), signed([unload()]));
}

#[test]
fn a_model_kept_for_a_search_leaves_once_its_stay_is_over_without_another_word() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    assert_eq!(rested(&mut rig), signed([]));
    rig.pass(Duration::from_mins(6));
    assert_eq!(rig.tick(), signed([unload()]));
}
