use std::time::Duration;

use sift_agent::known::WorkerKey;
use sift_agent::machine::{AgentEffect, AgentEvent};
use sift_model::priced::FormPriced;
use sift_model::unfit::Unfit;
use sift_proto::agent::{AgentTold, HostingStands};
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};

use crate::crowding::{
    CARD_LACKS, NO_ROOM, SMALL, TOTAL, assert_asked_alone, embedder, free, loading_beside_a_small_one, nowhere_and_why,
    out_of_memory, reader, sized, unable,
};
use crate::rig::{
    CARD, CPU, Lane, Rig, Tariff, call, called, crops, device, end, facts_told, joined_with, load_order, loaded, order,
    package, signed, start, tell, waits, worker,
};

const UNREAD: u64 = u64::MAX >> 1;
const EMBEDDING: u32 = 1;
const READING: u32 = 2;

fn embedding() -> PackageAt {
    package(1, ModelKind::Embedding)
}

fn reading() -> PackageAt {
    package(2, ModelKind::Reading)
}

fn embedder_unread() -> WorkerKey {
    worker(ModelKind::Embedding, CPU)
}

fn reader_unread() -> WorkerKey {
    worker(ModelKind::Reading, CPU)
}

fn failed(model: u32) -> WorkerNews {
    WorkerNews::Failed { call: 0, model, reason: "out of memory".to_owned() }
}

fn awaited(why: &str) -> (HostingStands, String) {
    (HostingStands::Awaited, why.to_owned())
}

fn alone_where_no_memory_is_read() -> Rig {
    let unread = || vec![device(CPU, UNREAD, UNREAD)];
    let mut rig = joined_with(unread(), sized());
    rig.ask(1, EngineAsk::Works { busy: true });
    rig.uses(1, 7, &embedding());
    rig.uses(1, 8, &reading());
    rig.ask(1, waits(7, 1_000));
    rig.news(embedder_unread(), loaded(EMBEDDING, &embedding()));
    rig.read(unread());
    rig.ask(1, waits(7, 0));
    let load = [start(reader_unread()), load_order(reader_unread(), READING, &reading())];
    assert_eq!(rig.ask(1, call(100, 8, Lane::Bulk, crops())), load);
    assert_eq!(rig.news(reader_unread(), out_of_memory()), [end(reader_unread())]);
    rig.read(unread());
    assert_eq!(rig.tick(), signed([order(embedder_unread(), WorkerOrder::Unload { model: EMBEDDING })]));
    let [begun, ordered] = load;
    let left = rig.news(embedder_unread(), WorkerNews::Unloaded { model: EMBEDDING });
    assert_eq!(left, [end(embedder_unread()), begun, ordered]);
    rig
}

fn told(rig: &mut Rig) -> Vec<(HostingStands, String)> {
    let mut found = Vec::new();
    for effect in rig.ask(1, EngineAsk::Status) {
        if let AgentEffect::Tell { told: AgentTold::State(state), .. } = effect {
            found.extend(state.hostings.into_iter().map(|hosting| (hosting.stands, hosting.why)));
        }
    }
    found
}

fn worked_for(stands: HostingStands) -> (HostingStands, String) {
    (stands, "work waits for it".to_owned())
}

#[test]
fn a_model_that_failed_beside_another_where_no_memory_is_read_runs_its_call_once_it_has_landed_alone() {
    let mut rig = alone_where_no_memory_is_read();
    let landed = [facts_told(1, 8, &reading(), 8), called(reader_unread(), 1, READING, Lane::Bulk, crops())];
    assert_eq!(rig.news(reader_unread(), loaded(READING, &reading())), landed);
}

#[test]
fn a_model_that_fails_beside_another_and_then_alone_where_no_memory_is_read_is_told_as_unable() {
    let mut rig = alone_where_no_memory_is_read();
    let why = "the processor could not load it: out of memory";
    assert_eq!(rig.news(reader_unread(), out_of_memory()), [end(reader_unread()), unable(100, why), unable(0, why)]);
}

fn both_loading() -> Rig {
    let mut rig = joined_with(vec![device(CARD, TOTAL, TOTAL)], sized());
    rig.ask(1, EngineAsk::Works { busy: true });
    rig.uses(1, 7, &embedding());
    rig.uses(1, 8, &reading());
    let first = [start(embedder()), load_order(embedder(), EMBEDDING, &embedding())];
    assert_eq!(rig.ask(1, waits(7, 1_000)), first);
    let second = [start(reader()), load_order(reader(), READING, &reading())];
    assert_eq!(rig.ask(1, call(100, 8, Lane::Bulk, crops())), second);
    rig
}

fn assert_each_tried_alone(rig: &mut Rig, why: &str) {
    assert_eq!(nowhere_and_why(rig), [awaited(why), awaited(why)]);
    free(rig, TOTAL);
    assert_eq!(rig.tick(), signed([start(embedder()), load_order(embedder(), EMBEDDING, &embedding())]));
    let reason = format!("the model cannot be loaded on any device of this agent: {NO_ROOM}");
    let struck = tell(1, AgentTold::Unable { call: 0, model: 7, reason });
    let second = [end(embedder()), struck, start(reader()), load_order(reader(), READING, &reading())];
    assert_eq!(rig.news(embedder(), failed(EMBEDDING)), second);
    let landed = [facts_told(1, 8, &reading(), 8), called(reader(), 1, READING, Lane::Bulk, crops())];
    assert_eq!(rig.news(reader(), loaded(READING, &reading())), landed);
}

#[test]
fn of_two_loads_that_ran_at_once_and_failed_neither_is_struck_before_it_was_tried_alone() {
    let mut rig = both_loading();
    assert_eq!(rig.news(embedder(), failed(EMBEDDING)), [end(embedder())]);
    assert_eq!(rig.news(reader(), out_of_memory()), [end(reader())]);
    assert_each_tried_alone(&mut rig, NO_ROOM);
}

#[test]
fn of_two_loads_that_ran_at_once_and_whose_workers_ended_each_is_tried_again_after_its_pause() {
    let mut rig = both_loading();
    for worker in [reader(), embedder()] {
        let effects = rig.feed(AgentEvent::Ended { worker, why: "it crashed".to_owned() });
        assert_eq!(effects.first(), Some(&end(worker)));
    }
    rig.pass(Duration::from_secs(10));
    let owed = rig.tick();
    assert!(owed.contains(&load_order(embedder(), EMBEDDING, &embedding())), "{owed:?}");
    let asked = rig.ask(1, call(101, 8, Lane::Bulk, crops()));
    assert!(asked.contains(&load_order(reader(), READING, &reading())), "{asked:?}");
}

#[test]
fn a_load_that_another_model_was_put_beside_and_left_again_is_not_struck_when_it_fails() {
    let mut rig = both_loading();
    rig.news(embedder(), loaded(EMBEDDING, &embedding()));
    rig.ask(1, waits(7, 0));
    rig.news(embedder(), WorkerNews::Unloaded { model: EMBEDDING });
    assert_eq!(rig.news(reader(), out_of_memory()), [end(reader())]);
    assert_eq!(nowhere_and_why(&mut rig), [awaited(NO_ROOM)]);
}

#[test]
fn a_model_without_room_is_told_as_awaited_only_while_a_call_waits_for_it() {
    let mut rig = loading_beside_a_small_one();
    rig.news(reader(), out_of_memory());
    assert_eq!(nowhere_and_why(&mut rig), [awaited(NO_ROOM)]);
    rig.ask(1, EngineAsk::Withdraw { id: 100 });
    assert_eq!(nowhere_and_why(&mut rig), []);
    rig.ask(1, waits(8, 10));
    assert_eq!(nowhere_and_why(&mut rig), [awaited(NO_ROOM)]);
}

#[test]
fn a_model_without_room_is_told_as_awaited_while_an_engine_seeks_it_and_no_longer_once_that_engine_left() {
    let mut rig = loading_beside_a_small_one();
    rig.news(reader(), out_of_memory());
    rig.ask(1, EngineAsk::Withdraw { id: 100 });
    rig.sought(1, &[8]);
    rig.join(2);
    assert_eq!(nowhere_and_why(&mut rig), [awaited(NO_ROOM)]);
    rig.feed(AgentEvent::Left { engine: 1 });
    rig.join(1);
    assert_eq!(nowhere_and_why(&mut rig), []);
}

#[test]
fn a_model_that_only_the_engine_that_left_sought_is_no_longer_awaited_though_another_engine_uses_it() {
    let mut rig = loading_beside_a_small_one();
    rig.news(reader(), out_of_memory());
    rig.ask(1, EngineAsk::Withdraw { id: 100 });
    rig.sought(1, &[8]);
    rig.join(2);
    rig.uses(2, 8, &package(2, ModelKind::Reading));
    assert_eq!(nowhere_and_why(&mut rig), [awaited(NO_ROOM)]);
    rig.feed(AgentEvent::Left { engine: 1 });
    rig.join(1);
    assert_eq!(nowhere_and_why(&mut rig), []);
}

#[test]
fn a_model_that_is_only_sought_is_tried_alone_at_the_next_tick_though_no_reading_changed() {
    let mut rig = loading_beside_a_small_one();
    rig.ask(1, EngineAsk::Withdraw { id: 100 });
    rig.sought(1, &[8]);
    rig.news(reader(), out_of_memory());
    assert_asked_alone(&mut rig);
}

#[test]
fn a_model_that_the_processor_struck_is_still_told_as_awaited_for_the_card() {
    let devices = |on_card| vec![device(CARD, TOTAL, on_card), device(CPU, TOTAL, TOTAL)];
    let on_processor = worker(ModelKind::Reading, CPU);
    let mut rig = loading_beside_a_small_one();
    rig.news(reader(), out_of_memory());
    assert!(rig.read(devices(0)).contains(&load_order(on_processor, READING, &reading())));
    let why_not_the_card = format!("{NO_ROOM}; {CARD_LACKS}");
    assert_eq!(told(&mut rig).get(1), Some(&(HostingStands::Loading, why_not_the_card)));
    assert_eq!(rig.news(on_processor, out_of_memory()), [end(on_processor)]);
    let struck = "the processor could not load it: out of memory";
    let short = "card 0 has too little memory free for it: it is loaded once 13.4 GB are free there, with the \
     tenth that stays free, and 1.0 GB are now, counting what sift's own models hold";
    assert_eq!(nowhere_and_why(&mut rig), [awaited(&format!("{NO_ROOM}; {struck}; {short}"))]);
    let left = [end(embedder()), unable(100, struck), unable(0, struck)];
    assert_eq!(rig.read(vec![device(CPU, TOTAL, TOTAL)]), left);
    assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Out, struck.to_owned())]);
}

fn loads(effects: &[AgentEffect]) -> Vec<u32> {
    let size = |effect: &AgentEffect| {
        if let AgentEffect::Order { order: WorkerOrder::Load(load), .. } = effect { Some(load.size) } else { None }
    };
    effects.iter().filter_map(size).collect()
}

fn asked_to_leave(rig: &mut Rig) {
    free(rig, TOTAL - SMALL);
    assert_eq!(rig.tick(), signed([order(embedder(), WorkerOrder::Unload { model: EMBEDDING })]));
    rig.news(embedder(), WorkerNews::Unloaded { model: EMBEDDING });
}

#[test]
fn a_model_of_which_one_form_is_struck_is_still_told_as_awaited_for_the_other() {
    let two_forms = Tariff(Box::new(|package, device| {
        let mut list = (sized().0)(package, device)?;
        let narrow = |form: &FormPriced| FormPriced { size: form.size / 2, ..form.clone() };
        let more: Vec<FormPriced> =
            list.forms.iter().filter(|_| package.kind == ModelKind::Reading).map(narrow).collect();
        list.forms.extend(more);
        Ok(list)
    }));
    let mut rig = joined_with(vec![device(CARD, TOTAL, TOTAL)], two_forms);
    rig.ask(1, EngineAsk::Works { busy: true });
    rig.uses(1, 7, &embedding());
    rig.uses(1, 8, &reading());
    rig.ask(1, waits(7, 1_000));
    rig.news(embedder(), loaded(EMBEDDING, &embedding()));
    free(&mut rig, TOTAL - SMALL);
    rig.ask(1, waits(7, 0));
    rig.ask(1, waits(8, 1_000));
    let sizes = [(); 2].map(|()| loads(&rig.news(reader(), out_of_memory())));
    asked_to_leave(&mut rig);
    free(&mut rig, TOTAL);
    let alone = loads(&rig.tick());
    rig.ask(1, waits(7, 1_000_000));
    let next = rig.news(reader(), out_of_memory());
    assert_eq!((sizes, alone, loads(&next)), ([vec![2], vec![]], vec![2], vec![32]));
    assert_eq!(nowhere_and_why(&mut rig), [awaited(NO_ROOM)]);
}

#[test]
fn a_model_whose_files_are_named_in_another_folder_is_tried_anew_beside_the_others() {
    let mut rig = loading_beside_a_small_one();
    rig.news(reader(), out_of_memory());
    free(&mut rig, TOTAL - SMALL);
    let elsewhere = PackageAt { folder: "elsewhere".to_owned(), ..reading() };
    assert_eq!(rig.uses(1, 8, &elsewhere), [start(reader()), load_order(reader(), READING, &elsewhere)]);
    assert_eq!(told(&mut rig).last(), Some(&worked_for(HostingStands::Loading)));
}

#[test]
fn a_form_that_was_struck_is_no_longer_spoken_of_once_the_files_are_named_in_another_folder() {
    let mut rig = joined_with(vec![device(CARD, TOTAL, TOTAL)], sized());
    rig.uses(1, 8, &reading());
    rig.ask(1, waits(8, 1_000));
    rig.news(reader(), failed(1));
    assert_eq!(told(&mut rig), [(HostingStands::Out, NO_ROOM.to_owned())]);
    rig.uses(1, 8, &PackageAt { folder: "elsewhere".to_owned(), ..reading() });
    assert_eq!(told(&mut rig), [worked_for(HostingStands::Loading)]);
}

#[test]
fn a_model_that_landed_alone_is_no_longer_told_as_refused_for_room() {
    let mut rig = loading_beside_a_small_one();
    rig.news(reader(), out_of_memory());
    assert_asked_alone(&mut rig);
    rig.news(reader(), loaded(READING, &reading()));
    assert_eq!(told(&mut rig), [worked_for(HostingStands::In)]);
}

#[test]
fn a_card_that_left_and_came_back_is_told_no_more_as_having_had_no_room() {
    let mut rig = loading_beside_a_small_one();
    rig.news(reader(), out_of_memory());
    rig.read(Vec::new());
    let back = rig.read(vec![device(CARD, TOTAL, TOTAL)]);
    assert_eq!(loads(&back), [4]);
    assert_eq!(told(&mut rig), [worked_for(HostingStands::Loading)]);
}

#[test]
fn a_layout_model_goes_on_loading_after_another_that_shares_its_lines_model_named_that_in_another_folder() {
    let lines = package(3, ModelKind::Lines);
    let elsewhere = PackageAt { folder: "elsewhere".to_owned(), ..package(3, ModelKind::Lines) };
    let named = |model: u32, beside: &PackageAt| {
        let layout = package(if model == 8 { 2 } else { 4 }, ModelKind::Layout);
        EngineAsk::Uses { model, package: layout, beside: Some(beside.clone()) }
    };
    let mut rig = joined_with(vec![device(CARD, TOTAL, TOTAL)], sized());
    rig.ask(1, named(8, &lines));
    rig.ask(1, named(9, &elsewhere));
    let folders = |effects: Vec<AgentEffect>| -> Vec<String> {
        let folder = |effect| {
            if let AgentEffect::Order { order: WorkerOrder::Load(load), .. } = effect {
                Some(load.package)
            } else {
                None
            }
        };
        effects.into_iter().filter_map(folder).collect()
    };
    assert_eq!(folders(rig.ask(1, waits(8, 1_000))), ["elsewhere", "models/2"]);
}

#[test]
fn a_layout_model_named_with_two_lines_models_is_told_once() {
    let mut rig = joined_with(
        vec![device(CARD, TOTAL, TOTAL)],
        Tariff(Box::new(|_, _| Err(Unfit::Config("no graph".to_owned())))),
    );
    for number in [3, 4] {
        let beside = Some(package(number, ModelKind::Lines));
        rig.ask(1, EngineAsk::Uses { model: number.into(), package: package(2, ModelKind::Layout), beside });
    }
    assert_eq!(told(&mut rig).len(), 3);
}

#[test]
fn a_model_named_again_in_the_same_folder_keeps_waiting_for_the_device_alone() {
    let mut rig = loading_beside_a_small_one();
    rig.news(reader(), out_of_memory());
    free(&mut rig, TOTAL - SMALL);
    let gives_way = [order(embedder(), WorkerOrder::Unload { model: EMBEDDING })];
    assert_eq!(rig.uses(1, 8, &reading()), gives_way);
    assert_eq!(nowhere_and_why(&mut rig), [awaited(NO_ROOM)]);
}

#[test]
fn a_layout_model_whose_lines_model_is_named_in_another_folder_is_tried_anew_beside_the_others() {
    let (layout, lines) = (package(2, ModelKind::Layout), package(3, ModelKind::Lines));
    let pages = worker(ModelKind::Layout, CARD);
    let named =
        |beside: &PackageAt| EngineAsk::Uses { model: 8, package: layout.clone(), beside: Some(beside.clone()) };
    let mut rig = joined_with(vec![device(CARD, TOTAL, TOTAL)], sized());
    rig.uses(1, 7, &embedding());
    rig.ask(1, named(&lines));
    rig.ask(1, waits(7, 1_000));
    rig.news(embedder(), loaded(EMBEDDING, &embedding()));
    free(&mut rig, TOTAL - SMALL);
    rig.ask(1, waits(8, 1_000));
    rig.news(pages, failed(3));
    free(&mut rig, TOTAL - SMALL);
    let elsewhere = PackageAt { folder: "elsewhere".to_owned(), ..lines };
    let again = [start(pages), load_order(pages, 2, &elsewhere), load_order(pages, 3, &layout)];
    assert_eq!(rig.ask(1, named(&elsewhere)), again);
}
