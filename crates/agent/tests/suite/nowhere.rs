use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sift_agent::known::{DeviceRead, WorkerKey};
use sift_agent::machine::{AgentEffect, AgentEvent};
use sift_agent::reading::MOST_DEVICES_READ;
use sift_model::formula::Purpose;
use sift_model::prepared_rows::PreparedRows;
use sift_model::priced::{FormPriced, ModelPriced};
use sift_model::rung::Rung;
use sift_model::unfit::Unfit;
use sift_plan::hosting::DevicePlace;
use sift_proto::agent::HostingStands;
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::worker::{ModelKind, WorkerNews};

use crate::crowding::{
    NO_ROOM, TOTAL, assert_asked_alone, embedder, loading_beside_a_small_one, nowhere_and_why, out_of_memory, reader,
    sized, unable,
};
use crate::folders::loads;
use crate::renewal::hostings;
use crate::rig::{
    CARD, CPU, GIB, HUNDREDTH, LOAD, Lane, Rig, Tariff, call, called, crops, device, end, facts_told, joined_with,
    load_order, loaded, package, quoted, rows, signed, start, waits, worker,
};

const DAMAGED: &str = "the processor could not load it: the file is damaged";
const TOO_SMALL: &str = "card 0 is too small for it: it takes at least 10.8 GB, and beyond the tenth kept \
     free card 0 has 9.6 GB";
const LACKING: &str = "has too little memory free for it: it is loaded once 13.4 GB are free there, with the \
     tenth that stays free, and 0.0 GB are now, counting what sift's own models hold";
const TURN: &str = "it is loaded as soon as its turn comes";
pub(crate) const SECOND_CARD: DevicePlace = DevicePlace::Card(1);

pub(crate) fn reading() -> PackageAt {
    package(2, ModelKind::Reading)
}

pub(crate) fn reader_at(place: DevicePlace) -> WorkerKey {
    worker(ModelKind::Reading, place)
}

fn failed(reason: &str) -> WorkerNews {
    WorkerNews::Failed { call: 0, model: 2, reason: reason.to_owned() }
}

pub(crate) fn asked(rig: &mut Rig, id: u64) -> Vec<AgentEffect> {
    rig.ask(1, call(id, 8, Lane::Bulk, crops()))
}

pub(crate) fn named_on(devices: Vec<DeviceRead>, tariff: Tariff) -> (Rig, Vec<AgentEffect>) {
    let mut rig = joined_with(devices, tariff);
    rig.uses(1, 9, &package(1, ModelKind::Embedding));
    let told = rig.uses(1, 8, &reading());
    (rig, told)
}

fn out(why: &str) -> [(HostingStands, String); 1] {
    [(HostingStands::Out, why.to_owned())]
}

pub(crate) fn awaited(why: &str) -> [(HostingStands, String); 1] {
    [(HostingStands::Awaited, why.to_owned())]
}

pub(crate) fn one_card(total: u64) -> Vec<DeviceRead> {
    vec![device(CARD, total, total)]
}

fn struck_on_the_processor_and_then_on_the_card() -> (Rig, Vec<AgentEffect>) {
    let devices = |on_card| vec![device(CARD, TOTAL, on_card), device(CPU, TOTAL, TOTAL)];
    let (mut rig, _) = named_on(devices(0), sized());
    let first = [start(reader_at(CPU)), load_order(reader_at(CPU), 2, &reading())];
    assert_eq!(asked(&mut rig, 100), first);
    assert_eq!(rig.news(reader_at(CPU), failed("the file is damaged")), [end(reader_at(CPU))]);
    rig.pass(Duration::from_secs(1));
    rig.read(devices(TOTAL));
    assert_eq!(rig.tick(), signed([start(reader()), load_order(reader(), 2, &reading())]));
    let struck = rig.news(reader(), out_of_memory());
    (rig, struck)
}

#[test]
fn a_model_struck_on_the_processor_and_then_on_the_card_is_unable_with_both_reasons() {
    let (_, struck) = struck_on_the_processor_and_then_on_the_card();
    let both = format!("{NO_ROOM}; {DAMAGED}");
    assert_eq!(struck, [end(reader()), unable(100, &both), unable(0, &both)]);
}

#[test]
fn a_model_struck_on_the_processor_and_then_on_the_card_is_unable_once_the_card_has_left() {
    let (mut rig, _) = struck_on_the_processor_and_then_on_the_card();
    assert_eq!(rig.read(vec![device(CPU, TOTAL, TOTAL)]), [unable(0, DAMAGED)]);
    assert_eq!(asked(&mut rig, 101), [unable(101, DAMAGED)]);
    assert_eq!(nowhere_and_why(&mut rig), out(DAMAGED));
}

#[test]
fn a_model_struck_on_two_cards_keeps_the_reason_of_the_one_that_stays() {
    let cards = [CARD, SECOND_CARD];
    let (mut rig, _) = named_on(cards.map(|place| device(place, TOTAL, TOTAL)).to_vec(), sized());
    asked(&mut rig, 100);
    for place in cards {
        rig.news(reader_at(place), failed("out of memory"));
    }
    let why = |number: u32| format!("card {number} could not load it: out of memory");
    assert_eq!(nowhere_and_why(&mut rig), out(&format!("{}; {}", why(0), why(1))));
    assert_eq!(rig.read(vec![device(SECOND_CARD, TOTAL, TOTAL)]), [unable(0, &why(1))]);
}

#[test]
fn a_model_whose_smallest_form_no_device_can_hold_is_unable_as_soon_as_it_is_named() {
    let (mut rig, told) = named_on(one_card(10 * GIB), sized());
    assert_eq!(told, [unable(0, TOO_SMALL)]);
    assert_eq!(asked(&mut rig, 100), [unable(100, TOO_SMALL)]);
    assert_eq!(nowhere_and_why(&mut rig), out(TOO_SMALL));
}

pub(crate) fn weighing(bytes: u64) -> Tariff {
    Tariff(Box::new(move |package, device| Ok(quoted(package, device, bytes, LOAD))))
}

#[test]
fn a_model_that_fills_the_empty_device_but_a_tenth_is_able_and_one_byte_more_is_not() {
    let counted = |bytes| named_on(one_card(1_000), weighing(bytes)).1.len();
    assert_eq!([counted(900), counted(901)], [0, 1]);
}

#[test]
fn a_model_that_a_small_card_cannot_hold_is_served_by_the_processor_and_the_status_says_why_no_card_does() {
    let (text, small) = (package(1, ModelKind::Embedding), 2_400_000_000);
    let of_rows = PreparedRows::of(Purpose::Embedding, Rung { rows: 64, tokens: 4_096 });
    let needed = of_rows.needs(Purpose::Embedding, 692_918_971);
    let mut rig = joined_with(vec![device(CARD, small, small), device(CPU, 64 * GIB, 64 * GIB)], weighing(needed));
    rig.uses(1, 9, &text);
    rig.ask(1, waits(9, 1 << 20));
    rig.tick();
    rig.news(worker(ModelKind::Embedding, CPU), loaded(1, &text));
    let why = "card 0 is too small for it: it takes at least 2.2 GB, and beyond the tenth kept free card 0 has 2.1 GB";
    assert_eq!(hostings(&mut rig), [(HostingStands::In, why.to_owned())]);
}

fn layout_with_lines() -> EngineAsk {
    let beside = Some(package(3, ModelKind::Lines));
    EngineAsk::Uses { model: 8, package: package(2, ModelKind::Layout), beside }
}

#[test]
fn a_layout_model_that_only_fits_without_its_lines_model_is_unable() {
    let named = |hundredths: u64| {
        joined_with(one_card(1_000 * HUNDREDTH), weighing(hundredths * HUNDREDTH)).ask(1, layout_with_lines())
    };
    let why = "card 0 is too small for it: it takes at least 9.1 GB, and beyond the tenth kept free card 0 has 9.0 GB";
    assert_eq!([named(450), named(451)], [vec![], vec![unable(0, why)]]);
}

#[test]
fn a_model_that_waits_is_unable_once_a_reading_shows_the_device_too_small_and_able_once_it_has_grown_again() {
    let (mut rig, told) = named_on(vec![device(CARD, TOTAL, 0)], sized());
    assert_eq!((told, asked(&mut rig, 100)), (vec![], vec![]));
    let shrunk = [unable(100, TOO_SMALL), unable(0, TOO_SMALL)];
    assert_eq!(rig.read(vec![device(CARD, 10 * GIB, 0)]), shrunk);
    assert_eq!(rig.read(vec![device(CARD, 10 * GIB, 1)]), []);
    rig.read(vec![device(CARD, TOTAL, 0)]);
    assert_eq!(asked(&mut rig, 101), []);
    assert_eq!(nowhere_and_why(&mut rig), awaited(&format!("card 0 {LACKING}")));
}

#[test]
fn a_model_whose_calls_were_answered_as_unable_is_not_loaded_for_them_once_a_device_can_hold_it() {
    let (mut rig, _) = named_on(vec![device(CARD, TOTAL, 0)], sized());
    asked(&mut rig, 100);
    rig.read(vec![device(CARD, 10 * GIB, 0)]);
    rig.pass(Duration::from_mins(1));
    assert_eq!(rig.read(one_card(TOTAL)), []);
    assert_eq!(rig.tick(), signed([]));
}

#[test]
fn a_search_that_was_answered_as_unable_loads_nothing_once_a_device_can_hold_the_model() {
    let text = package(1, ModelKind::Embedding);
    let sought = |rig: &mut Rig| rig.sought(1, &[9]);
    let called = |rig: &mut Rig| rig.ask(1, call(100, 9, Lane::Search, rows()));
    let asks: [fn(&mut Rig) -> Vec<AgentEffect>; 2] = [sought, called];
    for ask in asks {
        let mut rig = joined_with(vec![device(CARD, TOTAL, 0)], weighing(10 * GIB));
        rig.uses(1, 9, &text);
        assert_eq!(loads(ask(&mut rig)), []);
        rig.read(vec![device(CARD, 10 * GIB, 0)]);
        assert_eq!(nowhere_and_why(&mut rig), out(TOO_SMALL));
        assert_eq!(rig.read(one_card(TOTAL)), []);
        assert_eq!(rig.tick(), signed([]));
        assert_eq!(rig.sought(1, &[9]), [start(embedder()), load_order(embedder(), 1, &text)]);
    }
}

#[test]
fn a_model_that_was_unable_is_loaded_once_a_device_comes_that_can_hold_it() {
    let (mut rig, _) = named_on(one_card(10 * GIB), sized());
    rig.ask(1, waits(8, 1_000));
    let grown = vec![device(CARD, 10 * GIB, 10 * GIB), device(SECOND_CARD, TOTAL, TOTAL)];
    let second = reader_at(SECOND_CARD);
    assert_eq!(rig.read(grown), [start(second), load_order(second, 2, &reading())]);
}

#[test]
fn a_card_that_takes_the_place_of_another_in_one_reading_leaves_no_model_unable() {
    let (mut rig, _) = named_on(vec![device(CARD, TOTAL, 0)], sized());
    asked(&mut rig, 100);
    let second = reader_at(SECOND_CARD);
    let devices = vec![device(SECOND_CARD, TOTAL, TOTAL), device(CPU, GIB, GIB)];
    assert_eq!(rig.read(devices), [start(second), load_order(second, 2, &reading())]);
}

pub(crate) fn by_folder(package: &PackageAt, device: &DeviceRead) -> Result<ModelPriced, Unfit> {
    let whole = quoted(package, device, 100, LOAD);
    let narrow = |form: &FormPriced| FormPriced { size: form.size / 2, bytes: form.bytes / 2, ..form.clone() };
    let withheld = (package.folder == "withheld").then_some("provider.library");
    let forms = match package.folder.as_str() {
        "formless" | "withheld" => Vec::new(),
        "small" => whole.forms.iter().map(narrow).collect(),
        "ladder" => whole.forms.iter().map(narrow).chain(whole.forms.clone()).collect(),
        "gone" => return Err(Unfit::Config("no graph".to_owned())),
        _ => whole.forms,
    };
    Ok(ModelPriced { forms, withheld })
}

pub(crate) fn in_folder(folder: &str) -> PackageAt {
    PackageAt { folder: folder.to_owned(), ..reading() }
}

pub(crate) fn foldered(total: u64, folder: &str) -> (Rig, Vec<AgentEffect>) {
    let mut rig = joined_with(one_card(total), Tariff(Box::new(by_folder)));
    rig.uses(1, 9, &package(1, ModelKind::Embedding));
    let told = rig.uses(1, 8, &in_folder(folder));
    (rig, told)
}

#[test]
fn a_model_of_which_no_device_has_a_form_is_unable_and_says_so() {
    let (mut rig, told) = foldered(1_000, "formless");
    let why = "there is no form of it for card 0";
    assert_eq!(told, [unable(0, why)]);
    assert_eq!(nowhere_and_why(&mut rig), out(why));
}

#[test]
fn a_model_whose_form_waits_for_a_library_is_unable_and_says_which_and_what_to_do() {
    let (mut rig, told) = foldered(1_000, "withheld");
    let why = "card 0 cannot run it: provider.library does not lie among the libraries, and `sift setup` brings them";
    assert_eq!(told, [unable(0, why)]);
    assert_eq!(nowhere_and_why(&mut rig), out(why));
}

#[test]
fn a_model_whose_files_are_not_whole_is_told_with_that_alone_though_a_card_has_no_form_of_it() {
    let words_only = Tariff(Box::new(|package, device| {
        if device.place == CPU { Err(Unfit::Config("no graph".to_owned())) } else { by_folder(package, device) }
    }));
    let mut rig = joined_with(vec![device(CARD, 1_000, 1_000), device(CPU, 1_000, 1_000)], words_only);
    rig.uses(1, 9, &package(1, ModelKind::Embedding));
    let why = Unfit::Config("no graph".to_owned()).to_string();
    assert_eq!(rig.uses(1, 8, &in_folder("formless")), [unable(0, &why)]);
}

#[test]
fn a_layout_model_without_a_form_of_its_lines_model_is_unable_and_says_so() {
    let mut rig = joined_with(one_card(1_000), Tariff(Box::new(by_folder)));
    let lines = PackageAt { folder: "formless".to_owned(), ..package(3, ModelKind::Lines) };
    let named = EngineAsk::Uses { model: 8, package: package(2, ModelKind::Layout), beside: Some(lines) };
    assert_eq!(rig.ask(1, named), [unable(0, "there is no form of its lines model for card 0")]);
}

#[test]
fn a_model_whose_small_form_was_struck_is_unable_where_the_large_one_does_not_fit() {
    let (mut rig, told) = foldered(100, "ladder");
    assert_eq!((told, loads(asked(&mut rig, 100)).len()), (vec![], 1));
    let why = format!(
        "{NO_ROOM}; card 0 is too small for it: it takes at least 0.1 GB, and beyond the tenth kept free card 0 has 0.0 GB"
    );
    assert_eq!(rig.news(reader(), out_of_memory()), [end(reader()), unable(100, &why), unable(0, &why)]);
}

pub(crate) fn until_gone(there: &Arc<AtomicBool>) -> Tariff {
    let lying = Arc::clone(there);
    Tariff(Box::new(move |package, device| {
        let whole = lying.load(Ordering::SeqCst);
        if whole { Ok(quoted(package, device, 100, LOAD)) } else { Err(Unfit::Config("no graph".to_owned())) }
    }))
}

#[test]
fn a_model_that_lies_loaded_is_not_told_as_unable_before_it_has_left_though_its_files_are_gone() {
    let there = Arc::new(AtomicBool::new(true));
    let (mut rig, _) = named_on(one_card(1_000), until_gone(&there));
    rig.sought(1, &[8]);
    rig.news(reader(), loaded(2, &reading()));
    there.store(false, Ordering::SeqCst);
    assert_eq!(rig.uses(1, 8, &reading()), [facts_told(1, 8, &reading(), 8)]);
    assert_eq!(asked(&mut rig, 100), [called(reader(), 1, 2, Lane::Bulk, crops())]);
    assert_eq!(nowhere_and_why(&mut rig), []);
    let gone = Unfit::Config("no graph".to_owned()).to_string();
    rig.ask(1, EngineAsk::Withdraw { id: 100 });
    assert_eq!(rig.news(reader(), WorkerNews::Unloaded { model: 2 }), [end(reader()), unable(0, &gone)]);
}

#[test]
fn a_load_that_fails_after_the_files_are_gone_is_told_with_both_reasons() {
    let there = Arc::new(AtomicBool::new(true));
    let (mut rig, _) = named_on(one_card(1_000), until_gone(&there));
    rig.sought(1, &[8]);
    there.store(false, Ordering::SeqCst);
    assert_eq!(rig.uses(1, 8, &reading()), []);
    let why = format!("{NO_ROOM}; {}", Unfit::Config("no graph".to_owned()));
    assert_eq!(rig.news(reader(), out_of_memory()), [end(reader()), unable(0, &why)]);
}

#[test]
fn a_reason_that_lies_in_the_files_is_told_once_beside_the_failure_of_another_device() {
    let carded = Tariff(Box::new(|package, device| {
        if device.place != CARD {
            return Err(Unfit::Config("no graph".to_owned()));
        }
        Ok(quoted(package, device, 100, LOAD))
    }));
    let devices = [CARD, SECOND_CARD, CPU].map(|place| device(place, 1_000, 1_000));
    let (mut rig, _) = named_on(devices.to_vec(), carded);
    rig.sought(1, &[8]);
    let why = format!("{NO_ROOM}; {}", Unfit::Config("no graph".to_owned()));
    assert_eq!(rig.news(reader(), out_of_memory()), [end(reader()), unable(0, &why)]);
}

#[test]
fn a_model_named_anew_is_priced_anew_on_each_of_as_many_devices_as_are_read() {
    let there = Arc::new(AtomicBool::new(true));
    let numbered = |number| device(DevicePlace::Card(u32::try_from(number).unwrap_or(0)), 1_000, 1_000);
    let (mut rig, told) = named_on((0..MOST_DEVICES_READ).map(numbered).collect(), until_gone(&there));
    assert_eq!(told, []);
    there.store(false, Ordering::SeqCst);
    assert_eq!(rig.uses(1, 8, &reading()), [unable(0, &Unfit::Config("no graph".to_owned()).to_string())]);
}

#[test]
fn a_model_of_which_a_failed_fetch_left_no_form_is_told_with_the_reason_of_the_fetch() {
    let mut rig = joined_with(one_card(1_000), Tariff(Box::new(by_folder)));
    let coming = in_folder("formless");
    rig.feed(AgentEvent::Fetching { package: coming.hash, folder: coming.folder.clone() });
    rig.uses(1, 8, &coming);
    let why = "the model's files could not be fetched to the agent's machine: no thread; end the engine with `sift \
         stop`, and its next call has them fetched anew";
    let failed = AgentEvent::Fetched { package: coming.hash, failed: Some("no thread".to_owned()) };
    assert_eq!(rig.feed(failed), [unable(0, why)]);
}

#[test]
fn a_model_that_no_load_failed_is_told_as_awaited_while_too_little_memory_is_free_and_something_wants_it() {
    let (mut rig, _) = named_on(vec![device(CARD, TOTAL, 0)], sized());
    assert_eq!(nowhere_and_why(&mut rig), []);
    asked(&mut rig, 100);
    assert_eq!(nowhere_and_why(&mut rig), awaited(&format!("card 0 {LACKING}")));
}

#[test]
fn a_card_that_first_had_no_room_and_then_struck_the_last_form_does_not_hide_that_another_device_lacks_memory() {
    let mut rig = loading_beside_a_small_one();
    rig.news(reader(), out_of_memory());
    assert_asked_alone(&mut rig);
    rig.read(vec![device(CARD, TOTAL, TOTAL), device(CPU, TOTAL, 0)]);
    assert_eq!(rig.news(reader(), out_of_memory()), [end(reader())]);
    assert_eq!(nowhere_and_why(&mut rig), awaited(&format!("{NO_ROOM}; the processor {LACKING}")));
}

#[test]
fn memory_that_the_models_of_sift_hold_is_not_told_as_lacking() {
    let (mut rig, _) = named_on(one_card(1_000), weighing(600));
    let embedder = worker(ModelKind::Embedding, CARD);
    rig.ask(1, waits(9, 1_000_000));
    rig.news(embedder, loaded(1, &package(1, ModelKind::Embedding)));
    rig.read(vec![device(CARD, 1_000, 400)]);
    asked(&mut rig, 100);
    assert_eq!(nowhere_and_why(&mut rig), awaited(TURN));
    rig.read(vec![device(CARD, 1_000, 50)]);
    assert_eq!(nowhere_and_why(&mut rig), awaited(&format!("card 0 {}", LACKING.replace("13.4", "0.1"))));
}
