use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use sift_agent::known::{MOST_MODELS, WorkerKey};
use sift_agent::machine::{AgentEffect, AgentEvent};
use sift_model::priced::ModelPriced;
use sift_model::unfit::Unfit;
use sift_proto::agent::{AgentTold, HostingStands, HostingTold};
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::worker::{ModelKind, ModelLoad, WorkerNews, WorkerOrder};

use crate::rig::{
    CARD, CPU, GIB, LOAD, Lane, MODEL_BYTES, Rig, Tariff, answer, answered, call, called, card_and_processor, device,
    end, facts_told, joined_with, load_order, loaded, package, quoted, rows, start, tell, waits, worker,
};

pub(crate) const WHOLE: &str = "whole";
const WORDS_ONLY: &str = "words-only";
const FORMLESS: &str = "formless";
const NARROW: &str = "narrow";
const SHELF: &str = "shelf";
pub(crate) const ELSEWHERE: &str = "elsewhere";
const FETCHING: &str =
    "the model's files are being fetched to the agent's machine: its meaning joins the search once they are there";
const UNFETCHED: &str = "the model cannot be loaded on any device of this agent: the model's files could not be \
     fetched to the agent's machine: no thread; end the engine with `sift stop`, and its next call has them \
     fetched anew";

pub(crate) fn by_folder() -> Tariff {
    Tariff(Box::new(|package, device| match package.folder.as_str() {
        WORDS_ONLY => Err(Unfit::Config("no graph".to_owned())),
        FORMLESS => Ok(ModelPriced { forms: Vec::new(), withheld: None }),
        NARROW if device.place == CARD => Ok(ModelPriced { forms: Vec::new(), withheld: None }),
        _ => Ok(quoted(package, device, MODEL_BYTES, LOAD)),
    }))
}

fn shelf_filled_later(there: &Arc<AtomicBool>) -> Rig {
    let lying = Arc::clone(there);
    let tariff = Tariff(Box::new(move |package, device| {
        if package.folder == SHELF && !lying.load(Ordering::SeqCst) {
            return Err(Unfit::Config("no graph".to_owned()));
        }
        Ok(quoted(package, device, MODEL_BYTES, LOAD))
    }));
    let mut rig = joined_with(card_and_processor(), tariff);
    rig.join(2);
    rig
}

pub(crate) fn text(folder: &str) -> PackageAt {
    PackageAt { folder: folder.to_owned(), ..package(1, ModelKind::Embedding) }
}

fn rowed() -> WorkerKey {
    worker(ModelKind::Embedding, CARD)
}

fn fetching(rig: &mut Rig, coming: &PackageAt) -> Vec<AgentEffect> {
    rig.feed(AgentEvent::Fetching { package: coming.hash, folder: coming.folder.clone() })
}

fn fetched(rig: &mut Rig, brought: &PackageAt, failed: Option<&str>) -> Vec<AgentEffect> {
    rig.feed(AgentEvent::Fetched { package: brought.hash, failed: failed.map(str::to_owned) })
}

fn two_engines() -> Rig {
    let mut rig = joined_with(card_and_processor(), by_folder());
    rig.join(2);
    rig
}

fn hostings(rig: &mut Rig) -> Vec<HostingTold> {
    let told = rig.ask(1, EngineAsk::Status);
    let states = told.into_iter().filter_map(|effect| {
        if let AgentEffect::Tell { told: AgentTold::State(state), .. } = effect { Some(state.hostings) } else { None }
    });
    states.flatten().collect()
}

fn stands(rig: &mut Rig) -> Vec<HostingStands> {
    hostings(rig).into_iter().map(|hosting| hosting.stands).collect()
}

pub(crate) fn whys(rig: &mut Rig) -> Vec<String> {
    hostings(rig).into_iter().map(|hosting| hosting.why).collect()
}

fn put_off_as_fetching(engine: u32, id: u64) -> [AgentEffect; 1] {
    [tell(engine, AgentTold::NotNow { call: id, reason: FETCHING.to_owned() })]
}

fn assert_loaded_from(rig: &mut Rig, folder: &str) {
    let ordered = rig.ask(1, call(900, 7, Lane::Bulk, rows()));
    assert_eq!(ordered, [start(rowed()), load_order(rowed(), 1, &text(folder))]);
}

#[test]
fn a_folder_that_cannot_load_does_not_take_the_place_of_one_that_loads() {
    for incomplete in [WORDS_ONLY, FORMLESS, ""] {
        let mut rig = two_engines();
        assert_eq!(rig.uses(1, 7, &text(WHOLE)), []);
        assert_eq!(rig.uses(2, 3, &text(incomplete)), []);
        assert_loaded_from(&mut rig, WHOLE);
    }
}

#[test]
fn an_engine_whose_own_folder_cannot_load_is_served_by_the_model_that_another_brought_in() {
    let whole = text(WHOLE);
    let mut rig = two_engines();
    rig.uses(1, 7, &whole);
    rig.sought(1, &[7]);
    rig.news(rowed(), loaded(1, &whole));
    assert_eq!(rig.uses(2, 3, &text(WORDS_ONLY)), [facts_told(2, 3, &whole, 2)]);
    assert_eq!(rig.ask(2, call(200, 3, Lane::Search, rows())), [called(rowed(), 1, 1, Lane::Search, rows())]);
    assert_eq!(rig.news(rowed(), answer(1)), [answered(2, 200)]);
}

#[test]
fn a_folder_that_loads_takes_the_place_of_another_that_loads_and_is_priced_once_on_each_device() {
    let pricings = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&pricings);
    let tariff = Tariff(Box::new(move |package, device| {
        counted.fetch_add(usize::from(package.folder == ELSEWHERE), Ordering::SeqCst);
        Ok(quoted(package, device, MODEL_BYTES, LOAD))
    }));
    let mut rig = joined_with(card_and_processor(), tariff);
    rig.uses(1, 7, &text(WHOLE));
    rig.uses(1, 7, &text(ELSEWHERE));
    assert_eq!(pricings.load(Ordering::SeqCst), card_and_processor().len());
    assert_loaded_from(&mut rig, ELSEWHERE);
}

#[test]
fn a_folder_that_cannot_load_gives_way_to_any_other_folder() {
    let mut rig = two_engines();
    rig.uses(1, 7, &text(WORDS_ONLY));
    assert_eq!(fetching(&mut rig, &text(SHELF)), []);
    assert_eq!(rig.uses(2, 3, &text(SHELF)), []);
    assert_eq!(stands(&mut rig), [HostingStands::Fetching]);
    assert_eq!(fetched(&mut rig, &text(SHELF), None), []);
    assert_loaded_from(&mut rig, SHELF);
}

#[test]
fn an_engine_without_files_of_a_model_leaves_the_reason_why_the_folder_of_another_cannot_load() {
    let mut rig = two_engines();
    let reason =
        format!("the model cannot be loaded on any device of this agent: {}", Unfit::Config("no graph".to_owned()));
    let unable = |engine, model| tell(engine, AgentTold::Unable { call: 0, model, reason: reason.clone() });
    assert_eq!(rig.uses(1, 7, &text(WORDS_ONLY)), [unable(1, 7)]);
    assert_eq!(rig.uses(2, 3, &text("")), [unable(1, 7), unable(2, 3)]);
}

#[test]
fn a_folder_that_cannot_load_does_not_take_the_place_of_one_that_is_being_fetched() {
    let mut rig = two_engines();
    fetching(&mut rig, &text(SHELF));
    assert_eq!(rig.uses(1, 7, &text(SHELF)), []);
    assert_eq!(rig.uses(2, 3, &text(WORDS_ONLY)), []);
    assert_eq!(stands(&mut rig), [HostingStands::Fetching]);
    assert_eq!(rig.ask(2, call(200, 3, Lane::Search, rows())), put_off_as_fetching(2, 200));
    assert_eq!(fetched(&mut rig, &text(SHELF), None), []);
    assert_loaded_from(&mut rig, SHELF);
}

#[test]
fn a_whole_folder_is_used_at_once_though_the_same_package_is_being_fetched_into_another() {
    for failed in [None, Some("the server is down")] {
        let mut rig = two_engines();
        fetching(&mut rig, &text(SHELF));
        rig.uses(2, 3, &text(SHELF));
        assert_eq!(rig.ask(2, call(200, 3, Lane::Search, rows())), put_off_as_fetching(2, 200));
        assert_eq!(rig.uses(1, 7, &text(WHOLE)), []);
        let served = [start(rowed()), load_order(rowed(), 1, &text(WHOLE))];
        assert_eq!(rig.ask(2, call(201, 3, Lane::Search, rows())), served);
        assert_eq!(fetched(&mut rig, &text(SHELF), failed), []);
        assert_eq!(stands(&mut rig), [HostingStands::Loading]);
    }
}

#[test]
fn a_model_that_works_is_not_told_as_fetched_while_its_files_come_into_another_folder() {
    let whole = text(WHOLE);
    let mut rig = two_engines();
    rig.uses(1, 7, &whole);
    rig.sought(1, &[7]);
    rig.news(rowed(), loaded(1, &whole));
    fetching(&mut rig, &text(SHELF));
    assert_eq!(rig.uses(2, 3, &text(SHELF)), [facts_told(2, 3, &whole, 2)]);
    assert_eq!(rig.ask(1, call(100, 7, Lane::Search, rows())), [called(rowed(), 1, 1, Lane::Search, rows())]);
    assert_eq!(stands(&mut rig), [HostingStands::In]);
    assert_eq!(fetched(&mut rig, &text(SHELF), Some("the server is down")), []);
    assert_eq!(stands(&mut rig), [HostingStands::In]);
}

#[test]
fn the_end_of_a_fetch_that_was_never_begun_changes_nothing() {
    for failed in [None, Some("the server is down")] {
        let mut rig = two_engines();
        rig.uses(1, 7, &text(WHOLE));
        assert_eq!(fetched(&mut rig, &text(WHOLE), failed), []);
        assert_eq!(stands(&mut rig), []);
        assert_loaded_from(&mut rig, WHOLE);
    }
}

pub(crate) fn paged(folder: &str, lines: &str) -> EngineAsk {
    let beside = Some(PackageAt { folder: lines.to_owned(), ..package(2, ModelKind::Lines) });
    let layout = PackageAt { folder: folder.to_owned(), ..package(1, ModelKind::Layout) };
    EngineAsk::Uses { model: 7, package: layout, beside }
}

pub(crate) fn loads(effects: Vec<AgentEffect>) -> Vec<ModelLoad> {
    let load = |effect| {
        if let AgentEffect::Order { order: WorkerOrder::Load(load), .. } = effect { Some(load) } else { None }
    };
    effects.into_iter().filter_map(load).collect()
}

#[test]
fn the_folders_of_a_layout_model_and_of_its_lines_model_are_each_kept_for_themselves() {
    let mut rig = two_engines();
    assert_eq!(rig.ask(1, paged(WHOLE, WHOLE)), []);
    assert_eq!(rig.ask(2, paged(ELSEWHERE, WORDS_ONLY)), []);
    let folders: Vec<String> = loads(rig.sought(1, &[7])).into_iter().map(|load| load.package).collect();
    assert_eq!(folders, [WHOLE, ELSEWHERE]);
}

fn unfetched(engine: u32, call: u64, model: u32) -> AgentEffect {
    tell(engine, AgentTold::Unable { call, model, reason: UNFETCHED.to_owned() })
}

#[test]
fn a_fetch_that_failed_before_its_engine_named_the_model_is_told_with_its_reason_until_the_next_fetch() {
    let there = Arc::new(AtomicBool::new(false));
    let mut rig = shelf_filled_later(&there);
    fetching(&mut rig, &text(SHELF));
    assert_eq!(fetched(&mut rig, &text(SHELF), Some("no thread")), []);
    assert_eq!(rig.uses(1, 7, &text(SHELF)), [unfetched(1, 0, 7)]);
    assert_eq!(fetched(&mut rig, &text(SHELF), Some("another reason")), []);
    assert_eq!(rig.uses(2, 3, &text(SHELF)), [unfetched(1, 0, 7), unfetched(2, 0, 3)]);
    assert_eq!(rig.ask(1, call(100, 7, Lane::Bulk, rows())), [unfetched(1, 100, 7)]);
    fetching(&mut rig, &text(SHELF));
    assert_eq!(rig.uses(1, 7, &text(SHELF)), []);
    there.store(true, Ordering::SeqCst);
    assert_eq!(fetched(&mut rig, &text(SHELF), None), []);
    assert_loaded_from(&mut rig, SHELF);
}

#[test]
fn files_laid_by_hand_after_a_fetch_failed_are_used_when_the_model_is_named_again() {
    let there = Arc::new(AtomicBool::new(false));
    let mut rig = shelf_filled_later(&there);
    fetching(&mut rig, &text(SHELF));
    fetched(&mut rig, &text(SHELF), Some("no thread"));
    assert_eq!(rig.uses(1, 7, &text(SHELF)), [unfetched(1, 0, 7)]);
    there.store(true, Ordering::SeqCst);
    assert_eq!(rig.uses(1, 7, &text(SHELF)), []);
    assert_loaded_from(&mut rig, SHELF);
}

#[test]
fn a_folder_that_loads_on_fewer_devices_does_not_take_the_place_of_one_that_loads_on_all() {
    let mut rig = two_engines();
    assert_eq!(rig.uses(1, 7, &text(WHOLE)), []);
    assert_eq!(rig.uses(2, 3, &text(NARROW)), []);
    assert_loaded_from(&mut rig, WHOLE);
}

#[test]
fn a_folder_that_loads_on_more_devices_takes_the_place_of_one_that_loads_on_fewer() {
    let mut rig = two_engines();
    assert_eq!(rig.uses(1, 7, &text(NARROW)), []);
    assert_eq!(rig.uses(2, 3, &text(WHOLE)), []);
    assert_loaded_from(&mut rig, WHOLE);
}

#[test]
fn a_fetch_that_failed_says_nothing_of_the_same_package_in_another_folder() {
    let mut rig = shelf_filled_later(&Arc::new(AtomicBool::new(false)));
    fetching(&mut rig, &text(SHELF));
    fetched(&mut rig, &text(SHELF), Some("no thread"));
    assert_eq!(rig.uses(1, 7, &text(WHOLE)), []);
    assert_eq!(rig.uses(2, 3, &text(SHELF)), []);
    assert_loaded_from(&mut rig, WHOLE);
}

fn numbered(number: usize) -> PackageAt {
    package(u8::try_from(number).unwrap_or(0), ModelKind::Embedding)
}

#[test]
fn fetches_that_failed_leave_room_for_the_next_one() {
    let mut rig = two_engines();
    for number in 0..MOST_MODELS {
        fetching(&mut rig, &numbered(number));
        fetched(&mut rig, &numbered(number), Some("no thread"));
    }
    let next = numbered(MOST_MODELS);
    fetching(&mut rig, &next);
    rig.uses(1, 7, &next);
    assert_eq!(rig.ask(1, call(100, 7, Lane::Search, rows())), put_off_as_fetching(1, 100));
}

#[test]
fn a_fetch_past_the_bound_on_those_under_way_is_not_waited_for() {
    let mut rig = two_engines();
    for number in 0..=MOST_MODELS {
        fetching(&mut rig, &numbered(number));
    }
    let (last, past) = (numbered(MOST_MODELS.saturating_sub(1)), numbered(MOST_MODELS));
    rig.uses(1, 7, &last);
    rig.uses(1, 8, &past);
    assert_eq!(rig.ask(1, call(100, 7, Lane::Search, rows())), put_off_as_fetching(1, 100));
    let ordered = [start(rowed()), load_order(rowed(), 2, &past)];
    assert_eq!(rig.ask(1, call(101, 8, Lane::Search, rows())), ordered);
}

#[test]
fn a_load_refused_after_its_folder_gave_way_to_another_goes_on_from_the_new_folder() {
    let mut rig = two_engines();
    rig.uses(1, 7, &text(WHOLE));
    rig.sought(1, &[7]);
    assert_eq!(rig.uses(1, 7, &text(ELSEWHERE)), []);
    let failed = WorkerNews::Failed { call: 0, model: 1, reason: "out of memory".to_owned() };
    let again = [end(rowed()), start(rowed()), load_order(rowed(), 1, &text(ELSEWHERE))];
    assert_eq!(rig.news(rowed(), failed), again);
}

#[test]
fn a_size_that_only_the_old_folder_had_is_not_loaded_once_the_model_left() {
    let tariff = Tariff(Box::new(|package, device| {
        let mut list = quoted(package, device, MODEL_BYTES, LOAD);
        if package.folder == ELSEWHERE {
            list.forms.iter_mut().for_each(|form| form.size = 8);
        }
        Ok(list)
    }));
    let mut rig = joined_with(vec![device(CARD, GIB, GIB)], tariff);
    rig.uses(1, 7, &text(WHOLE));
    rig.sought(1, &[7]);
    rig.news(rowed(), loaded(1, &text(WHOLE)));
    rig.uses(1, 7, &text(ELSEWHERE));
    rig.ask(1, waits(7, 1_000));
    let left = rig.news(rowed(), WorkerNews::Unloaded { model: 1 });
    let sizes: Vec<u32> = loads(left).into_iter().map(|load| load.size).collect();
    assert_eq!(sizes, [8]);
}

#[test]
fn a_folder_that_was_deleted_keeps_no_folder_out_that_serves_fewer_devices() {
    for deleted in [false, true] {
        let there = Arc::new(AtomicBool::new(true));
        let lying = Arc::clone(&there);
        let mut rig = joined_with(
            card_and_processor(),
            Tariff(Box::new(move |package, device| match package.folder.as_str() {
                SHELF if !lying.load(Ordering::SeqCst) => Err(Unfit::Config("no graph".to_owned())),
                NARROW if device.place == CARD => Ok(ModelPriced { forms: Vec::new(), withheld: None }),
                _ => Ok(quoted(package, device, MODEL_BYTES, LOAD)),
            })),
        );
        rig.join(2);
        rig.uses(1, 7, &text(SHELF));
        there.store(!deleted, Ordering::SeqCst);
        rig.uses(2, 3, &text(NARROW));
        let ordered = rig.ask(2, call(200, 3, Lane::Bulk, rows()));
        let on_processor = load_order(worker(ModelKind::Embedding, CPU), 1, &text(NARROW));
        let expected = if deleted { on_processor } else { load_order(rowed(), 1, &text(SHELF)) };
        assert!(ordered.contains(&expected), "deleted {deleted}: {ordered:?}");
    }
}
