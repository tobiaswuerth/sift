use std::time::Duration;

use sift_agent::known::WorkerKey;
use sift_agent::machine::{AgentEffect, AgentEvent};
use sift_model::unfit::Unfit;
use sift_proto::agent::AgentTold;
use sift_proto::asks::EngineAsk;
use sift_proto::worker::{ModelKind, VERSION, WorkerNews, WorkerSign};

use crate::rig::{
    CARD, CPU, GIB, LOAD, Lane, MODEL_BYTES, Rig, Tariff, answer, answered, call, called, card_and_processor, crops,
    device, embedding_in, end, facts_told, failed, joined_with, load_order, loaded, package, processor_only,
    quiet_sign, quoted, rows, signed, start, tariff, tell, worker,
};

const HUNG: &str = "the model worker gave no sign for ten seconds and was ended";
const CALL_OVERDUE: &str =
    "a call took ten times as long as calls of this model take here, and the model worker was ended";
const UNABLE: &str = "the model cannot be loaded on any device of this agent";

fn on_card() -> WorkerKey {
    worker(ModelKind::Embedding, CARD)
}

fn on_processor() -> WorkerKey {
    worker(ModelKind::Embedding, CPU)
}

fn failed_load(model: u32, reason: &str) -> WorkerNews {
    WorkerNews::Failed { call: 0, model, reason: reason.to_owned() }
}

fn loading_on_card() -> Rig {
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    rig.sought(1, &[7]);
    rig
}

fn loading_slowly() -> Rig {
    let slow = Tariff(Box::new(|package, device| Ok(quoted(package, device, MODEL_BYTES, Duration::from_secs(4)))));
    let mut rig = joined_with(card_and_processor(), slow);
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    rig.sought(1, &[7]);
    rig
}

fn tried_on_processor() -> [AgentEffect; 3] {
    let embedding = package(1, ModelKind::Embedding);
    [end(on_card()), start(on_processor()), load_order(on_processor(), 1, &embedding)]
}

fn tried_at_a_tick() -> Vec<AgentEffect> {
    let [ended, started, loaded] = tried_on_processor();
    vec![ended, quiet_sign(1), started, loaded]
}

#[test]
fn a_load_that_fails_on_the_card_is_tried_on_the_processor() {
    let mut rig = loading_on_card();
    assert_eq!(rig.news(on_card(), failed_load(1, "out of memory")), tried_on_processor());
}

#[test]
fn a_load_that_fails_on_every_device_fails_the_calls_that_wait_for_the_model() {
    let mut rig = loading_on_card();
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(1, call(101, 7, Lane::Bulk, rows()));
    rig.news(on_card(), failed_load(1, "out of memory"));
    let unable = |call| {
        tell(
            1,
            AgentTold::Unable {
                call,
                model: 7,
                reason: format!(
                    "{UNABLE}: card 0 could not load it: out of memory; the processor could not load it: the file is \
                     damaged"
                ),
            },
        )
    };
    let effects = rig.news(on_processor(), failed_load(1, "the file is damaged"));
    assert_eq!(effects, [end(on_processor()), unable(100), unable(101), unable(0)]);
}

#[test]
fn a_worker_that_fails_as_a_whole_is_ended_and_its_loading_model_moves_on() {
    let mut rig = loading_on_card();
    assert_eq!(rig.news(on_card(), failed_load(0, "the runtime is gone")), tried_on_processor());
}

#[test]
fn a_worker_of_another_release_is_ended_and_its_model_moves_on() {
    let mut rig = loading_on_card();
    let greeted = WorkerNews::Greeted { version: VERSION + 1 };
    assert_eq!(rig.news(on_card(), greeted), tried_on_processor());
    assert_eq!(rig.news(on_processor(), WorkerNews::Greeted { version: VERSION }), []);
}

#[test]
fn a_model_whose_lines_model_fails_to_load_is_placed_elsewhere() {
    let (layout, lines) = (package(1, ModelKind::Layout), package(2, ModelKind::Lines));
    let (card, processor) = (worker(ModelKind::Layout, CARD), worker(ModelKind::Layout, CPU));
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.ask(1, EngineAsk::Uses { model: 7, package: layout.clone(), beside: Some(lines.clone()) });
    rig.sought(1, &[7]);
    let effects = rig.news(card, failed_load(1, "out of memory"));
    let moved = [end(card), start(processor), load_order(processor, 1, &lines), load_order(processor, 2, &layout)];
    assert_eq!(effects, moved);
}

#[test]
fn a_model_that_cannot_be_priced_fails_its_calls_and_does_not_leave_them_waiting() {
    let tariff = Tariff(Box::new(|_, _| Err(Unfit::Config("no hidden size".to_owned()))));
    let mut rig = joined_with(card_and_processor(), tariff);
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    let effects = rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    let verdict = |effect: &AgentEffect| {
        matches!(effect, AgentEffect::Tell { engine: 1, told: AgentTold::Unable { call: 100, .. } })
    };
    assert_eq!(effects.iter().filter(|effect| verdict(effect)).count(), 1, "{effects:?}");
}

#[test]
fn a_call_that_fails_is_told_to_its_engine_and_the_model_is_loaded_again() {
    let embedding = package(1, ModelKind::Embedding);
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    let broke = WorkerNews::Failed { call: 1, model: 1, reason: "the device broke".to_owned() };
    let effects = rig.news(on_card(), broke);
    let told = failed(1, 100, 7, "the device broke");
    assert_eq!(effects, [told, end(on_card()), start(on_card()), load_order(on_card(), 1, &embedding)]);
}

#[test]
fn a_worker_that_ends_with_a_sound_call_in_hand_fails_that_call() {
    let embedding = package(1, ModelKind::Embedding);
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    let why = "the model worker ended".to_owned();
    let effects = rig.feed(AgentEvent::Ended { worker: on_card(), why });
    let told = failed(1, 100, 7, "the model worker ended");
    assert_eq!(effects, [told, end(on_card()), start(on_card()), load_order(on_card(), 1, &embedding)]);
}

#[test]
fn a_worker_that_ends_while_memory_was_short_leaves_its_call_to_be_asked_anew() {
    let embedding = package(1, ModelKind::Embedding);
    let card = |free| vec![device(CARD, 10 * GIB, free)];
    let mut rig = embedding_in(card(10 * GIB), CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.read(card(1));
    rig.pass(Duration::from_secs(1));
    rig.read(card(10 * GIB));
    rig.pass(Duration::from_secs(1));
    let why = "the model worker ended".to_owned();
    let effects = rig.feed(AgentEvent::Ended { worker: on_card(), why });
    assert_eq!(effects, [end(on_card())]);
    assert_eq!(rig.read(card(10 * GIB)), []);
    assert!(rig.tick().contains(&load_order(on_card(), 1, &embedding)));
    let resent = rig.news(on_card(), loaded(1, &embedding));
    assert_eq!(resent, [facts_told(1, 7, &embedding, 2), called(on_card(), 2, 1, Lane::Bulk, rows())]);
}

#[test]
fn a_worker_that_ends_on_a_call_sent_while_exactly_the_tenth_was_free_counts_against_that_call() {
    let sent = |free: u64| {
        let mut rig = embedding_in(vec![device(CARD, 10 * GIB, 10 * GIB)], CARD);
        rig.read(vec![device(CARD, 10 * GIB, free)]);
        rig.ask(1, call(100, 7, Lane::Bulk, rows()));
        let effects = rig.feed(AgentEvent::Ended { worker: on_card(), why: "it crashed".to_owned() });
        effects.contains(&failed(1, 100, 7, "it crashed"))
    };
    assert_eq!((sent(GIB), sent(GIB - 1)), (true, false));
}

#[test]
fn a_withdrawn_call_is_not_told_when_its_worker_ends() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(1, EngineAsk::Withdraw { id: 100 });
    let effects = rig.feed(AgentEvent::Ended { worker: on_card(), why: "gone".to_owned() });
    assert!(!effects.iter().any(|effect| matches!(effect, AgentEffect::Tell { .. })), "{effects:?}");
}

#[test]
fn a_device_that_leaves_ends_its_workers_and_moves_their_models() {
    let embedding = package(1, ModelKind::Embedding);
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    let effects = rig.read(processor_only());
    let told = failed(1, 100, 7, "the device left the machine");
    let moved = load_order(on_processor(), 1, &embedding);
    assert_eq!(effects, [told, end(on_card()), start(on_processor()), moved]);
}

#[test]
fn a_loading_worker_without_a_sign_for_ten_seconds_is_ended_at_the_tick() {
    let mut rig = loading_slowly();
    rig.pass(Duration::from_millis(9_999));
    assert!(!rig.tick().contains(&end(on_card())));
    rig.pass(Duration::from_millis(1));
    assert_eq!(rig.tick(), tried_at_a_tick());
}

#[test]
fn a_load_that_takes_ten_times_what_its_price_list_says_is_ended_though_its_worker_signs() {
    let mut rig = loading_on_card();
    rig.pass(Duration::from_millis(10));
    rig.news(on_card(), WorkerNews::Sign(WorkerSign::default()));
    assert!(!rig.tick().contains(&end(on_card())));
    rig.pass(Duration::from_millis(1));
    rig.news(on_card(), WorkerNews::Sign(WorkerSign::default()));
    assert_eq!(rig.tick(), tried_at_a_tick());
}

#[test]
fn a_loading_worker_that_signs_is_not_ended() {
    let mut rig = loading_slowly();
    rig.pass(Duration::from_secs(9));
    rig.news(on_card(), WorkerNews::Sign(WorkerSign::default()));
    rig.pass(Duration::from_secs(9));
    assert!(!rig.tick().contains(&end(on_card())));
    rig.pass(Duration::from_secs(1));
    assert!(rig.tick().contains(&end(on_card())));
}

#[test]
fn a_worker_with_a_call_in_hand_and_no_sign_for_ten_seconds_is_ended() {
    let embedding = package(1, ModelKind::Embedding);
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.pass(Duration::from_secs(10));
    let told = failed(1, 100, 7, CALL_OVERDUE);
    let again = [told, end(on_card()), quiet_sign(1), start(on_card()), load_order(on_card(), 1, &embedding)];
    assert_eq!(rig.tick(), again);
}

#[test]
fn a_worker_that_is_given_a_call_after_a_quiet_minute_has_ten_seconds_to_answer() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.pass(Duration::from_mins(1));
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.pass(Duration::from_secs(1));
    assert!(!rig.tick().contains(&end(on_card())));
    assert_eq!(rig.news(on_card(), answer(1)), [answered(1, 100)]);
}

#[test]
fn an_idle_worker_that_says_nothing_is_not_taken_for_hung() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.pass(Duration::from_secs(30));
    assert_eq!(rig.tick(), signed([]));
}

#[test]
fn a_decoder_given_a_turn_after_a_quiet_minute_has_ten_seconds_to_end_it() {
    let reading = package(1, ModelKind::Reading);
    let at = worker(ModelKind::Reading, CARD);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &reading);
    rig.sought(1, &[7]);
    rig.news(at, loaded(1, &reading));
    rig.pass(Duration::from_mins(1));
    rig.ask(1, call(100, 7, Lane::Bulk, crops()));
    rig.news(at, WorkerNews::Waits { model: 1 });
    rig.pass(Duration::from_secs(1));
    assert!(!rig.tick().contains(&end(at)));
}

#[test]
fn a_failure_told_of_a_model_the_agent_never_named_changes_nothing() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    let before = rig.ask(1, EngineAsk::Status);
    assert_eq!(rig.news(on_card(), failed_load(999, "no such model")), []);
    assert_eq!(rig.tick(), signed([]));
    assert_eq!(rig.ask(1, EngineAsk::Status), before);
}

#[test]
fn a_call_for_a_model_that_every_device_failed_to_load_is_failed_and_not_left_waiting() {
    let mut rig = loading_on_card();
    rig.news(on_card(), failed_load(1, "out of memory"));
    rig.news(on_processor(), failed_load(1, "the file is damaged"));
    let mut effects = rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    effects.extend(rig.tick());
    let verdicts = effects
        .iter()
        .filter(|effect| matches!(effect, AgentEffect::Tell { engine: 1, told: AgentTold::Unable { call: 100, .. } }))
        .count();
    assert_eq!(verdicts, 1, "{effects:?}");
}

fn four_second_calls() -> Rig {
    let slow = Tariff(Box::new(|package, device| {
        let mut priced = quoted(package, device, MODEL_BYTES, LOAD);
        priced.forms.iter_mut().for_each(|form| form.each = 2.0);
        Ok(priced)
    }));
    let embedding = package(1, ModelKind::Embedding);
    let mut rig = joined_with(card_and_processor(), slow);
    rig.uses(1, 7, &embedding);
    rig.sought(1, &[7]);
    rig.news(on_card(), loaded(1, &embedding));
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig
}

fn ended_with(reason: &str) -> Vec<AgentEffect> {
    let embedding = package(1, ModelKind::Embedding);
    let load = load_order(on_card(), 1, &embedding);
    vec![failed(1, 100, 7, reason), end(on_card()), quiet_sign(1), start(on_card()), load]
}

#[test]
fn a_worker_silent_for_ten_seconds_during_a_call_that_may_take_longer_is_ended_as_hung() {
    let mut rig = four_second_calls();
    rig.pass(Duration::from_secs(10));
    assert_eq!(rig.tick(), ended_with(HUNG));
}

#[test]
fn a_call_that_takes_ten_times_its_forecast_ends_its_worker_though_the_worker_signs() {
    let mut rig = four_second_calls();
    for _ in 0..7 {
        rig.pass(Duration::from_secs(5));
        rig.news(on_card(), WorkerNews::Sign(WorkerSign::default()));
    }
    rig.pass(Duration::from_millis(4_999));
    assert!(!rig.tick().contains(&end(on_card())));
    rig.pass(Duration::from_millis(1));
    assert_eq!(rig.tick(), ended_with(CALL_OVERDUE));
}
