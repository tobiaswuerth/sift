use std::time::Duration;

use sift_agent::known::{MOST_MODELS, WorkerKey};
use sift_agent::machine::AgentEffect;
use sift_model::unfit::Unfit;
use sift_proto::agent::{AgentTold, HostingStands};
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::calls::CallWork;
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder, WorkerSign};

use crate::rig::{
    CARD, CPU, Lane, Rig, Tariff, answer, call, called, card_and_processor, crops, device, embedding_in, end,
    joined_with, load_order, loaded, order, package, pictures, quoted, rows, signed, start, tariff, tell, waits,
    worker,
};

const UNABLE: &str = "the model cannot be loaded on any device of this agent";
const NO_PACKAGE: &str = "the agent holds no files of that model, and it is none that sift provides: put its folder, \
     named by its hash, into the agent's folder of models' files, then end the agent on its machine with \
     `sift agent --end` and start it again";
const BOTH_REFUSED: &str =
    "card 0 could not load it: out of memory; the processor could not load it: the file is damaged";
const CALL_OVERDUE: &str =
    "a call took ten times as long as calls of this model take here, and the model worker was ended";

fn rowed() -> WorkerKey {
    worker(ModelKind::Embedding, CARD)
}

fn pages() -> WorkerKey {
    worker(ModelKind::Layout, CARD)
}

fn layout_of(number: u8, lines: &PackageAt, rig: &mut Rig, engine_number: u32) -> Vec<AgentEffect> {
    let package = package(number, ModelKind::Layout);
    rig.ask(1, EngineAsk::Uses { model: engine_number, package, beside: Some(lines.clone()) })
}

#[test]
fn a_layout_model_with_lines_and_one_without_are_two_models() {
    let (layout, lines) = (package(1, ModelKind::Layout), package(2, ModelKind::Lines));
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &layout);
    layout_of(1, &lines, &mut rig, 8);
    assert_eq!(rig.sought(1, &[7]), [start(pages()), load_order(pages(), 1, &layout)]);
    assert_eq!(rig.sought(1, &[8]), [load_order(pages(), 2, &lines), load_order(pages(), 3, &layout)]);
}

fn two_layouts_sharing_lines() -> Rig {
    let lines = package(9, ModelKind::Lines);
    let mut rig = joined_with(card_and_processor(), tariff());
    layout_of(1, &lines, &mut rig, 7);
    layout_of(2, &lines, &mut rig, 8);
    rig
}

#[test]
fn a_companion_that_two_layouts_share_is_loaded_once_and_unloaded_with_its_last_user() {
    let lines = package(9, ModelKind::Lines);
    let (first, second) = (package(1, ModelKind::Layout), package(2, ModelKind::Layout));
    let mut rig = two_layouts_sharing_lines();
    assert_eq!(rig.sought(1, &[7]), [start(pages()), load_order(pages(), 1, &lines), load_order(pages(), 2, &first)]);
    assert_eq!(rig.sought(1, &[8]), [load_order(pages(), 3, &second)]);
    rig.news(pages(), loaded(1, &lines));
    rig.news(pages(), loaded(2, &first));
    rig.news(pages(), loaded(3, &second));
    for (number, id) in [(7, 100), (8, 101)] {
        rig.ask(1, call(id, number, Lane::Bulk, CallWork::Outline { pages: pictures(), lines: None }));
    }
    rig.news(pages(), answer(1));
    rig.news(pages(), answer(2));
    let unload = |model| order(pages(), WorkerOrder::Unload { model });
    assert_eq!(rig.ask(1, EngineAsk::Renew { model: 7 }), [unload(2)]);
    assert_eq!(rig.ask(1, EngineAsk::Renew { model: 8 }), [unload(1), unload(3)]);
}

#[test]
fn a_model_with_lines_is_refused_when_the_agent_has_room_for_only_one_of_the_two() {
    let mut rig = joined_with(card_and_processor(), tariff());
    let bound = u8::try_from(MOST_MODELS).unwrap_or(0);
    for number in 1..bound {
        assert_eq!(rig.uses(1, u32::from(number), &package(number, ModelKind::Embedding)), []);
    }
    let told = rig.ask(
        1,
        EngineAsk::Uses {
            model: 63,
            package: package(200, ModelKind::Layout),
            beside: Some(package(201, ModelKind::Lines)),
        },
    );
    let refused = |effect: &AgentEffect| matches!(effect, AgentEffect::Tell { told: AgentTold::Refused { call: 0, reason }, .. } if reason.starts_with("the agent knows as many models"));
    assert_eq!(told.iter().filter(|effect| refused(effect)).count(), 1, "{told:?}");
}

fn folder(folder: &str) -> PackageAt {
    PackageAt { folder: folder.to_owned(), ..package(1, ModelKind::Embedding) }
}

fn unreadable_in_one_folder() -> Tariff {
    Tariff(Box::new(|package, device| {
        if package.folder == "broken" {
            return Err(Unfit::Config("no hidden size".to_owned()));
        }
        Ok(quoted(package, device, 100, crate::rig::LOAD))
    }))
}

#[test]
fn a_package_named_again_in_another_folder_is_priced_anew() {
    let mut rig = joined_with(card_and_processor(), unreadable_in_one_folder());
    rig.uses(1, 7, &folder("broken"));
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rows())).len(), 1);
    rig.uses(1, 7, &folder("models/1"));
    assert_eq!(
        rig.ask(1, call(101, 7, Lane::Bulk, rows())),
        [start(rowed()), load_order(rowed(), 1, &folder("models/1"))]
    );
}

#[test]
fn a_call_for_a_package_the_agent_holds_no_folder_of_is_answered_unable_with_what_to_do() {
    let mut rig = joined_with(card_and_processor(), tariff());
    let reason = format!("{UNABLE}: {NO_PACKAGE}");
    let at_once = tell(1, AgentTold::Unable { call: 0, model: 7, reason: reason.clone() });
    assert_eq!(rig.uses(1, 7, &folder("")), [at_once]);
    let told = tell(1, AgentTold::Unable { call: 100, model: 7, reason });
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rows())), [told]);
}

#[test]
fn an_empty_folder_from_one_engine_leaves_the_folder_another_engine_named() {
    let text = package(1, ModelKind::Embedding);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &text);
    rig.join(2);
    rig.uses(2, 3, &folder(""));
    assert_eq!(rig.ask(2, call(100, 3, Lane::Bulk, rows())), [start(rowed()), load_order(rowed(), 1, &text)]);
}

#[test]
fn work_owed_for_a_number_that_now_names_another_package_is_forgotten() {
    let mut rig = joined_with(vec![device(CARD, 1_000, 150)], tariff());
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    assert_eq!(rig.ask(1, waits(7, 1_000)), []);
    rig.uses(1, 7, &package(2, ModelKind::Embedding));
    rig.pass(Duration::from_mins(1));
    rig.read(vec![device(CARD, 1_000, 1_000)]);
    assert_eq!(rig.tick(), signed([]));
}

#[test]
fn a_withdrawn_call_leaves_nothing_waiting_to_be_planned() {
    let mut rig = joined_with(vec![device(CARD, 1_000, 150)], tariff());
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rows())), []);
    rig.ask(1, EngineAsk::Withdraw { id: 100 });
    rig.pass(Duration::from_mins(1));
    rig.read(vec![device(CARD, 1_000, 1_000)]);
    assert_eq!(rig.tick(), signed([]));
}

#[test]
fn the_wish_of_a_search_is_dropped_when_the_last_engine_that_uses_the_model_leaves() {
    let mut rig = joined_with(vec![device(CARD, 1_000, 150)], tariff());
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    assert_eq!(rig.sought(1, &[7]), []);
    rig.ask(1, EngineAsk::Bye);
    rig.join(2);
    rig.pass(Duration::from_mins(1));
    rig.read(vec![device(CARD, 1_000, 1_000)]);
    let after = rig.tick();
    assert_eq!(after, [tell(2, AgentTold::Sign(sift_proto::agent::AgentSign::default()))]);
}

#[test]
fn a_renewal_from_an_engine_that_was_never_answered_unloads_nothing() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.join(2);
    rig.uses(2, 3, &package(1, ModelKind::Embedding));
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.news(rowed(), answer(1));
    assert_eq!(rig.ask(2, EngineAsk::Renew { model: 3 }), []);
    assert_eq!(rig.ask(1, EngineAsk::Renew { model: 7 }), [order(rowed(), WorkerOrder::Unload { model: 1 })]);
}

#[test]
fn a_joined_engine_that_closes_with_the_token_closes_the_agent() {
    let mut rig = joined_with(card_and_processor(), tariff());
    let close = EngineAsk::Close { token: "amber-token".to_owned() };
    assert_eq!(rig.ask(1, close), [AgentEffect::Close]);
}

fn rowed_call(rows: usize) -> CallWork {
    CallWork::Encode { rows: vec![vec![1]; rows] }
}

#[test]
fn a_call_with_more_rows_than_the_form_it_would_go_to_takes_is_answered_crowded() {
    let mut rig = embedding_in(card_and_processor(), CARD);
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rowed_call(17))), [tell(1, AgentTold::Crowded { call: 100 })]);
    let taken = rowed_call(16);
    assert_eq!(rig.ask(1, call(101, 7, Lane::Bulk, taken.clone())), [called(rowed(), 1, 1, Lane::Bulk, taken)]);
}

#[test]
fn a_model_that_every_device_refused_is_told_as_out_with_the_refusal() {
    let text = package(1, ModelKind::Embedding);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &text);
    rig.sought(1, &[7]);
    let failed = |reason: &str| WorkerNews::Failed { call: 0, model: 1, reason: reason.to_owned() };
    rig.news(rowed(), failed("out of memory"));
    rig.news(worker(ModelKind::Embedding, CPU), failed("the file is damaged"));
    let told = rig.ask(1, EngineAsk::Status);
    let out: Vec<_> = told
        .iter()
        .filter_map(|effect| {
            if let AgentEffect::Tell { told: AgentTold::State(state), .. } = effect {
                Some(state.hostings.iter().map(|one| (one.stands, one.why.clone())).collect::<Vec<_>>())
            } else {
                None
            }
        })
        .flatten()
        .collect();
    assert_eq!(out, [(HostingStands::Out, BOTH_REFUSED.to_owned())]);
}

#[test]
fn a_model_priced_on_one_device_is_not_told_as_unpriced_for_the_other() {
    let tariff = Tariff(Box::new(|package, device| {
        if device.place == CPU {
            return Err(Unfit::Config("no hidden size".to_owned()));
        }
        Ok(quoted(package, device, 100, crate::rig::LOAD))
    }));
    let mut rig = joined_with(card_and_processor(), tariff);
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    let told = rig.ask(1, EngineAsk::Status);
    let hostings: Vec<usize> = told
        .iter()
        .filter_map(|effect| {
            if let AgentEffect::Tell { told: AgentTold::State(state), .. } = effect {
                Some(state.hostings.len())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(hostings, [0]);
}

#[test]
fn a_device_that_comes_after_a_pair_was_named_gets_both_models() {
    let (layout, lines) = (package(1, ModelKind::Layout), package(2, ModelKind::Lines));
    let mut rig = joined_with(Vec::new(), tariff());
    layout_of(1, &lines, &mut rig, 7);
    rig.read(card_and_processor());
    assert_eq!(rig.sought(1, &[7]), [start(pages()), load_order(pages(), 1, &lines), load_order(pages(), 2, &layout)]);
}

#[test]
fn a_crop_refused_by_a_model_that_is_leaving_is_asked_again_and_not_told() {
    let reading = package(1, ModelKind::Reading);
    let at = worker(ModelKind::Reading, CARD);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &reading);
    rig.sought(1, &[7]);
    rig.news(at, loaded(1, &reading));
    rig.ask(1, call(100, 7, Lane::Bulk, crops()));
    rig.ask(1, call(101, 7, Lane::Bulk, crops()));
    rig.news(at, answer(1));
    rig.ask(1, EngineAsk::Renew { model: 7 });
    let refused = WorkerNews::Refused { call: 2, reason: "the model was put out".to_owned() };
    assert_eq!(rig.news(at, refused), []);
    rig.news(at, WorkerNews::Unloaded { model: 1 });
    let mut effects = rig.tick();
    effects.extend(rig.news(at, loaded(1, &reading)));
    assert!(effects.contains(&called(at, 3, 1, Lane::Bulk, crops())), "{effects:?}");
}

fn loading_beside_a_call() -> Rig {
    let ranking = package(2, ModelKind::Ranking);
    let mut rig = embedding_in(card_and_processor(), CARD);
    rig.uses(1, 8, &ranking);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.sought(1, &[8]);
    rig
}

fn gone(rig: &mut Rig) -> Vec<AgentEffect> {
    rig.feed(sift_agent::machine::AgentEvent::Ended { worker: rowed(), why: "gone".to_owned() })
}

#[test]
fn a_load_lost_with_its_worker_while_a_call_was_in_hand_is_tried_again_and_after_the_second_time_only_alone() {
    let ranking = package(2, ModelKind::Ranking);
    let mut rig = loading_beside_a_call();
    assert!(gone(&mut rig).contains(&load_order(rowed(), 2, &ranking)));
    let text = package(1, ModelKind::Embedding);
    rig.news(rowed(), loaded(1, &text));
    rig.ask(1, call(101, 7, Lane::Bulk, rows()));
    let effects = gone(&mut rig);
    assert!(!effects.contains(&load_order(rowed(), 2, &ranking)), "{effects:?}");
    assert!(effects.contains(&load_order(worker(ModelKind::Embedding, CPU), 2, &ranking)), "{effects:?}");
}

#[test]
fn a_turn_that_takes_ten_times_the_longest_one_ends_its_worker_though_the_worker_signs() {
    let reading = package(1, ModelKind::Reading);
    let at = worker(ModelKind::Reading, CARD);
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.uses(1, 7, &reading);
    rig.sought(1, &[7]);
    rig.news(at, loaded(1, &reading));
    rig.ask(1, call(100, 7, Lane::Bulk, crops()));
    rig.news(at, WorkerNews::Waits { model: 1 });
    rig.news(at, WorkerNews::Turned { model: 1, micros: 2_000_000, waits: true });
    for _ in 0..3 {
        rig.pass(Duration::from_secs(6));
        rig.news(at, WorkerNews::Sign(WorkerSign::default()));
    }
    rig.pass(Duration::from_millis(1_999));
    assert!(!rig.tick().contains(&end(at)));
    rig.pass(Duration::from_millis(1));
    let effects = rig.tick();
    assert!(effects.contains(&end(at)), "{effects:?}");
    let reason = |effect: &AgentEffect| matches!(effect, AgentEffect::Tell { told: AgentTold::Failed { reason, .. }, .. } if reason == CALL_OVERDUE);
    assert_eq!(effects.iter().filter(|effect| reason(effect)).count(), 1, "{effects:?}");
}

#[test]
fn a_bulk_call_asked_anew_goes_after_the_searches_that_wait() {
    let card = |free| vec![device(CARD, 10 << 30, free)];
    let text = package(1, ModelKind::Embedding);
    let mut rig = embedding_in(card(10 << 30), CARD);
    rig.ask(1, call(100, 7, Lane::Bulk, rows()));
    rig.ask(1, call(101, 7, Lane::Search, rows()));
    rig.read(card(1));
    rig.pass(Duration::from_secs(1));
    rig.read(card(10 << 30));
    rig.pass(Duration::from_secs(1));
    gone(&mut rig);
    rig.read(card(10 << 30));
    rig.tick();
    let resent = rig.news(rowed(), loaded(1, &text));
    assert!(resent.contains(&called(rowed(), 2, 1, Lane::Search, rows())), "{resent:?}");
}

#[test]
fn every_engine_that_uses_a_model_is_told_once_it_cannot_be_loaded_under_its_own_number() {
    let mut rig = joined_with(card_and_processor(), tariff());
    rig.join(2);
    rig.uses(1, 7, &package(1, ModelKind::Embedding));
    rig.uses(2, 3, &package(1, ModelKind::Embedding));
    rig.sought(1, &[7]);
    let failed = |reason: &str| WorkerNews::Failed { call: 0, model: 1, reason: reason.to_owned() };
    rig.news(rowed(), failed("out of memory"));
    let effects = rig.news(worker(ModelKind::Embedding, CPU), failed("the file is damaged"));
    let reason = format!("{UNABLE}: {BOTH_REFUSED}");
    let unable = |engine, model| tell(engine, AgentTold::Unable { call: 0, model, reason: reason.clone() });
    assert_eq!(effects, [end(worker(ModelKind::Embedding, CPU)), unable(1, 7), unable(2, 3)]);
}
