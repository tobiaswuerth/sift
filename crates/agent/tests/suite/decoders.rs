use std::time::Duration;

use sift_agent::known::WorkerKey;
use sift_agent::machine::AgentEffect;
use sift_plan::hosting::DevicePlace;
use sift_proto::agent::AgentTold;
use sift_proto::calls::{AnswerWork, ModelAnswer};
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};

use crate::rig::{
    CALL_SIZE, CARD, GIB, Lane, Rig, answer, answered, call, called, card_and_processor, crops, device, facts_told,
    joined_with, load_order, loaded, loaded_seating, order, package, rows, seating, start, tariff, tell, waits, worker,
};

fn reader() -> WorkerKey {
    worker(ModelKind::Reading, CARD)
}

fn reading_in() -> Rig {
    let reading = package(1, ModelKind::Reading);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &reading);
    rig.sought(1, &[7]);
    assert_eq!(rig.news(reader(), loaded(1, &reading)), [facts_told(1, 7, &reading, 8)]);
    rig
}

fn turn() -> AgentEffect {
    order(reader(), WorkerOrder::Turn { model: 1 })
}

const fn turned_with_more() -> WorkerNews {
    WorkerNews::Turned { model: 1, micros: 100, waits: true }
}

const fn turned_out() -> WorkerNews {
    WorkerNews::Turned { model: 1, micros: 100, waits: false }
}

#[test]
fn a_decoders_crops_are_passed_into_its_pool_up_to_twice_its_seats() {
    let mut rig = reading_in();
    for id in 0..8 {
        assert_eq!(
            rig.ask(1, call(100 + id, 7, Lane::Bulk, crops())),
            [called(reader(), 1 + id, 1, Lane::Bulk, crops())]
        );
    }
    assert_eq!(rig.ask(1, call(108, 7, Lane::Bulk, crops())), []);
    assert_eq!(rig.news(reader(), answer(1)), [answered(1, 100), called(reader(), 9, 1, Lane::Bulk, crops())]);
}

fn pooled_by(rig: &mut Rig, most: u64) -> usize {
    let ids = (0..most).map(|id| 100_u64.saturating_add(id));
    ids.take_while(|id| !rig.ask(1, call(*id, 7, Lane::Bulk, crops())).is_empty()).count()
}

#[test]
fn a_decoders_pool_follows_the_seats_its_worker_tells_whatever_the_size_of_its_form() {
    let reading = package(1, ModelKind::Reading);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &reading);
    rig.sought(1, &[7]);
    let told = rig.news(reader(), loaded_seating(1, &reading, 16));
    let facts = seating(&reading, 16);
    assert_eq!(told, [tell(1, AgentTold::Facts { model: 7, facts, size: CALL_SIZE, ahead: 32 })]);
    assert_eq!(pooled_by(&mut rig, 40), 32);
}

fn shared_by_two_cards(rig: &mut Rig, first: u64) -> [usize; 2] {
    let effects: Vec<AgentEffect> =
        (first..).take(6).flat_map(|id| rig.ask(1, call(id, 7, Lane::Bulk, crops()))).collect();
    let handed = |number| {
        let there = worker(ModelKind::Reading, DevicePlace::Card(number));
        let to_it = |effect: &&AgentEffect| matches!(effect, AgentEffect::Order { worker, order: WorkerOrder::Call(_) } if *worker == there);
        effects.iter().filter(to_it).count()
    };
    [handed(0), handed(1)]
}

#[test]
fn crops_are_dealt_to_the_cards_by_what_the_turns_they_shared_took() {
    let reading = package(1, ModelKind::Reading);
    let cards = [0, 1].map(|number| device(DevicePlace::Card(number), 10 * GIB, 10 * GIB));
    let mut rig = joined_with(cards.to_vec(), tariff());
    rig.uses(1, 7, &reading);
    rig.sought(1, &[7]);
    rig.news(reader(), loaded(1, &reading));
    rig.ask(1, waits(7, 1_000_000));
    rig.pass(Duration::from_secs(1));
    rig.tick();
    rig.news(worker(ModelKind::Reading, DevicePlace::Card(1)), loaded(1, &reading));
    assert_eq!(shared_by_two_cards(&mut rig, 100), [3, 3]);
    for id in 1..=6 {
        let card = worker(ModelKind::Reading, DevicePlace::Card(u32::from(id % 2 == 0)));
        let [turn, micros] = if id % 2 == 0 { [30_000, 1_000] } else { [10_000, 90_000] };
        rig.news(card, WorkerNews::Waits { model: 1 });
        rig.news(card, WorkerNews::Answer(ModelAnswer { id, micros, work: AnswerWork::Written { texts: Vec::new() } }));
        rig.news(card, WorkerNews::Turned { model: 1, micros: turn, waits: false });
    }
    assert_eq!(shared_by_two_cards(&mut rig, 200), [5, 1]);
}

#[test]
fn a_decoder_that_waits_is_given_one_turn_and_the_next_only_when_it_has_turned() {
    let mut rig = reading_in();
    rig.ask(1, call(100, 7, Lane::Bulk, crops()));
    assert_eq!(rig.news(reader(), WorkerNews::Waits { model: 1 }), [turn()]);
    assert_eq!(rig.news(reader(), WorkerNews::Waits { model: 1 }), []);
    assert_eq!(rig.news(reader(), turned_with_more()), [turn()]);
    assert_eq!(rig.news(reader(), turned_out()), []);
    assert_eq!(rig.news(reader(), answer(1)), [answered(1, 100)]);
}

#[test]
fn a_refused_crop_is_told_and_frees_its_place_in_the_pool() {
    let mut rig = reading_in();
    for id in 0..9 {
        rig.ask(1, call(100 + id, 7, Lane::Bulk, crops()));
    }
    let refused = WorkerNews::Refused { call: 1, reason: "the crop is too large".to_owned() };
    let told = tell(1, sift_proto::agent::AgentTold::Refused { call: 100, reason: "the crop is too large".to_owned() });
    assert_eq!(rig.news(reader(), refused), [told, called(reader(), 9, 1, Lane::Bulk, crops())]);
}

#[test]
fn a_search_waits_behind_one_turn_and_no_more() {
    let text = package(2, ModelKind::Embedding);
    let searching = worker(ModelKind::Embedding, CARD);
    let mut rig = reading_in();
    rig.uses(1, 8, &text);
    rig.sought(1, &[8]);
    rig.news(searching, loaded(2, &text));
    rig.ask(1, call(100, 7, Lane::Bulk, crops()));
    rig.news(reader(), WorkerNews::Waits { model: 1 });
    assert_eq!(rig.ask(1, call(200, 8, Lane::Search, rows())), []);
    assert_eq!(rig.news(reader(), turned_with_more()), [called(searching, 2, 2, Lane::Search, rows())]);
    assert_eq!(rig.news(searching, answer(2)), [answered(1, 200), turn()]);
}

#[test]
fn a_crop_marked_as_a_search_is_work_like_any_other_and_holds_no_call_back() {
    let text = package(2, ModelKind::Embedding);
    let embedder = worker(ModelKind::Embedding, CARD);
    let mut rig = reading_in();
    rig.uses(1, 8, &text);
    rig.sought(1, &[8]);
    rig.news(embedder, loaded(2, &text));
    for id in 0..8 {
        let passed = called(reader(), 1 + id, 1, Lane::Bulk, crops());
        assert_eq!(rig.ask(1, call(100 + id, 7, Lane::Search, crops())), [passed]);
    }
    assert_eq!(rig.ask(1, call(108, 7, Lane::Search, crops())), []);
    assert_eq!(rig.ask(1, call(200, 8, Lane::Bulk, rows())), [called(embedder, 9, 2, Lane::Bulk, rows())]);
}

#[test]
fn a_describing_model_takes_turns_as_a_reading_model_does() {
    let describing = package(1, ModelKind::Describing);
    let at = worker(ModelKind::Describing, CARD);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &describing);
    assert_eq!(rig.sought(1, &[7]), [start(at), load_order(at, 1, &describing)]);
    rig.news(at, loaded(1, &describing));
    rig.ask(1, call(100, 7, Lane::Bulk, crops()));
    assert_eq!(rig.news(at, WorkerNews::Waits { model: 1 }), [order(at, WorkerOrder::Turn { model: 1 })]);
}

#[test]
fn a_decoder_with_a_crop_in_its_pool_is_not_unloaded_as_a_model_nothing_waits_for() {
    let mut rig = reading_in();
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, crops())), [called(reader(), 1, 1, Lane::Bulk, crops())]);
    rig.pass(std::time::Duration::from_mins(6));
    rig.ask(1, sift_proto::asks::EngineAsk::Works { busy: false });
    let effects = rig.tick();
    let unload = order(reader(), WorkerOrder::Unload { model: 1 });
    assert!(!effects.contains(&unload), "{effects:?}");
}
