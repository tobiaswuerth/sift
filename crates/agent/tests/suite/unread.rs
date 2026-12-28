use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sift_agent::known::{CardsRead, DeviceRead, DevicesRead, DevicesSampled, SampleTaken};
use sift_agent::machine::{AgentEffect, AgentEvent};
use sift_model::priced::PROCESSOR_GRAPHS;
use sift_model::unfit::Unfit;
use sift_proto::agent::AgentTold;
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::worker::ModelKind;

use crate::crowding::{nowhere_and_why, out_of_memory, reader, unable};
use crate::folders::whys;
use crate::nowhere::{asked, awaited, in_folder, named_on, reader_at, reading, until_gone, weighing};
use crate::rig::{
    CARD, CPU, GIB, HUNDREDTH, LOAD, Lane, Rig, Tariff, called, crops, device, end, load_order, loaded, package,
    quoted, sampled, start, tell, waits,
};

pub(crate) const TOTAL: u64 = 1_000 * HUNDREDTH;
pub(crate) const DAMAGED: &str = "damaged";
const CARDS_UNREAD: &str =
    "no device read so far can run it, and the graphics driver has not yet said which cards there are";
const UNPRICED: &str = "the model cannot be loaded on any device of this agent";

fn read_before_the_cards(rig: &mut Rig, free: u64) -> Vec<AgentEffect> {
    read_with(rig, free, CardsRead::Awaited)
}

fn read_with(rig: &mut Rig, free: u64, cards: CardsRead) -> Vec<AgentEffect> {
    let at = rig.now;
    rig.feed(sampled(vec![device(CPU, 1_000, free)], cards, at))
}

pub(crate) fn graphless() -> Unfit {
    Unfit::Part { file: PROCESSOR_GRAPHS.to_owned(), what: "holds no graph".to_owned() }
}

fn unanswered() -> CardsRead {
    CardsRead::Unanswered { why: "the graphics driver did not answer in time".to_owned() }
}

fn on_the_card_alone() -> Rig {
    let carded = Tariff(Box::new(|package, device| {
        if package.folder == DAMAGED {
            Err(Unfit::Config("no graph".to_owned()))
        } else if device.place == CARD {
            Ok(quoted(package, device, 100, LOAD))
        } else {
            Err(graphless())
        }
    }));
    let mut rig = Rig::new(carded);
    read_before_the_cards(&mut rig, 1_000);
    rig.join(1);
    rig.uses(1, 9, &package(1, ModelKind::Embedding));
    rig
}

fn waiting_for_the_cards() -> Rig {
    let mut rig = on_the_card_alone();
    assert_eq!(rig.uses(1, 8, &reading()), []);
    assert_eq!(asked(&mut rig, 100), []);
    rig
}

fn loaded_from_the_card(rig: &mut Rig) -> Vec<AgentEffect> {
    rig.read(vec![device(CARD, 1_000, 1_000), device(CPU, 1_000, 1_000)])
}

#[test]
fn a_model_that_only_a_card_can_run_waits_for_the_first_reading_of_the_cards_and_is_then_loaded() {
    let mut rig = waiting_for_the_cards();
    assert_eq!(read_before_the_cards(&mut rig, 900), []);
    assert_eq!(nowhere_and_why(&mut rig), awaited(CARDS_UNREAD));
    assert_eq!(loaded_from_the_card(&mut rig), [start(reader()), load_order(reader(), 2, &reading())]);
}

fn told_of_both(why: &str) -> [AgentEffect; 3] {
    let text = AgentTold::Unable { call: 0, model: 9, reason: format!("{UNPRICED}: {why}") };
    [tell(1, text), unable(100, why), unable(0, why)]
}

#[test]
fn a_model_that_only_a_card_can_run_is_unable_once_the_cards_were_read_and_there_is_none() {
    let mut rig = waiting_for_the_cards();
    let why = graphless().to_string();
    assert_eq!(rig.read(vec![device(CPU, 1_000, 1_000)]), told_of_both(&why));
}

#[test]
fn a_driver_that_gives_no_answer_is_named_as_the_reason_until_it_answers_and_brings_the_cards() {
    let mut rig = waiting_for_the_cards();
    let why = format!("{}; no card is known: the graphics driver did not answer in time", graphless());
    assert_eq!(read_with(&mut rig, 1_000, unanswered()), told_of_both(&why));
    assert_eq!(asked(&mut rig, 101), [unable(101, &why)]);
    assert_eq!(read_with(&mut rig, 1_000, unanswered()), []);
    loaded_from_the_card(&mut rig);
    assert_eq!(asked(&mut rig, 102), [start(reader()), load_order(reader(), 2, &reading())]);
}

#[test]
fn a_model_whose_files_are_missing_or_damaged_is_told_so_at_once_whatever_is_known_of_the_cards() {
    let damaged = Unfit::Config("no graph".to_owned()).to_string();
    for cards in [CardsRead::Awaited, unanswered(), CardsRead::Done] {
        let mut rig = on_the_card_alone();
        read_with(&mut rig, 1_000, cards);
        assert_eq!(rig.uses(1, 8, &in_folder(DAMAGED)), [unable(0, &damaged)]);
        let missing = package(3, ModelKind::Reading);
        let told = rig.uses(1, 7, &PackageAt { folder: String::new(), ..missing });
        let said = |effect: &AgentEffect| format!("{effect:?}").contains("the agent holds no files of that model");
        assert_eq!(told.iter().map(said).collect::<Vec<_>>(), [true]);
    }
}

#[test]
fn a_model_whose_files_could_not_be_fetched_is_told_so_at_once_though_the_cards_are_not_read_yet() {
    let mut rig = on_the_card_alone();
    let coming = in_folder(DAMAGED);
    rig.feed(AgentEvent::Fetching { package: coming.hash, folder: coming.folder.clone() });
    rig.uses(1, 8, &coming);
    let told = rig.feed(AgentEvent::Fetched { package: coming.hash, failed: Some("no thread".to_owned()) });
    let why = "the model's files could not be fetched to the agent's machine: no thread; end the engine with `sift \
         stop`, and its next call has them fetched anew";
    assert_eq!(told, [unable(0, why)]);
}

#[test]
fn a_model_too_large_for_the_processor_is_told_with_that_and_with_what_the_driver_did() {
    let mut rig = Rig::new(weighing(901 * HUNDREDTH));
    let (devices, at) = (vec![device(CPU, 1_000 * HUNDREDTH, 1_000 * HUNDREDTH)], rig.now);
    rig.feed(sampled(devices, unanswered(), at));
    rig.join(1);
    rig.uses(1, 9, &package(1, ModelKind::Embedding));
    let why = "the processor is too small for it: it takes at least 9.1 GB, and beyond the tenth kept free the \
         processor has 9.0 GB; no card is known: the graphics driver did not answer in time";
    assert_eq!(rig.uses(1, 8, &reading()), [unable(0, why)]);
}

fn cards_kept(rig: &mut Rig, free: u64, cards: CardsRead) -> Vec<AgentEffect> {
    rig.pass(Duration::from_secs(1));
    let devices = vec![device(CARD, TOTAL, free.saturating_mul(HUNDREDTH)), device(CPU, GIB, GIB)];
    let at = rig.now;
    rig.feed(sampled(devices, cards, at))
}

fn taken(rig: &mut Rig) -> Vec<u64> {
    let mut told = Vec::new();
    for effect in rig.ask(1, EngineAsk::Status) {
        if let AgentEffect::Tell { told: AgentTold::State(state), .. } = effect {
            told.extend(state.hostings.iter().map(|hosting| hosting.bytes));
        }
    }
    told
}

#[test]
fn a_reading_that_the_driver_missed_teaches_nothing_of_the_cards_and_the_next_one_does() {
    let (mut rig, _) = named_on(vec![device(CARD, TOTAL, TOTAL), device(CPU, GIB, GIB)], weighing(300 * HUNDREDTH));
    rig.ask(1, waits(8, 1_000));
    rig.news(reader(), loaded(2, &reading()));
    cards_kept(&mut rig, 1_000, CardsRead::Missed);
    cards_kept(&mut rig, 500, CardsRead::Done);
    assert_eq!(taken(&mut rig), [500 * HUNDREDTH]);
}

#[test]
fn a_driver_that_stopped_answering_is_told_beside_the_models_on_its_cards_and_mended_by_its_next_answer() {
    let (mut rig, _) = named_on(vec![device(CARD, TOTAL, TOTAL), device(CPU, 1_000, 1_000)], weighing(300 * HUNDREDTH));
    rig.ask(1, waits(8, 1_000));
    rig.news(reader(), loaded(2, &reading()));
    cards_kept(&mut rig, 700, CardsRead::Done);
    let worked = whys(&mut rig);
    cards_kept(&mut rig, 700, CardsRead::Missed);
    assert_eq!(whys(&mut rig), worked);
    cards_kept(&mut rig, 700, unanswered());
    assert_eq!(whys(&mut rig), [CARDS_SILENT.to_owned(), unplaced("3.0 GB", "0.9 GB")]);
    cards_kept(&mut rig, 700, CardsRead::Done);
    assert_eq!(whys(&mut rig), worked);
}

#[test]
fn a_driver_that_stopped_answering_is_not_told_beside_a_model_on_the_processor() {
    let (mut rig, _) = named_on(vec![device(CPU, GIB, GIB)], weighing(300 * HUNDREDTH / GIB));
    rig.ask(1, waits(8, 1_000));
    rig.news(reader_at(CPU), loaded(2, &reading()));
    let worked = whys(&mut rig);
    let at = rig.now;
    rig.feed(sampled(vec![device(CPU, GIB, GIB)], unanswered(), at));
    assert_eq!(whys(&mut rig), worked);
}

#[test]
fn a_driver_that_gives_no_answer_is_not_told_where_a_load_failed_and_the_files_are_damaged_since() {
    let there = Arc::new(AtomicBool::new(true));
    let (mut rig, _) = named_on(vec![device(CPU, 1_000, 1_000)], until_gone(&there));
    rig.sought(1, &[8]);
    read_with(&mut rig, 1_000, unanswered());
    there.store(false, Ordering::SeqCst);
    rig.uses(1, 8, &reading());
    let why = format!("the processor could not load it: out of memory; {}", Unfit::Config("no graph".to_owned()));
    assert_eq!(rig.news(reader_at(CPU), out_of_memory()), [end(reader_at(CPU)), unable(0, &why)]);
}

fn processor_read(rig: &mut Rig, hundredths: u64, processor: SampleTaken) -> Vec<AgentEffect> {
    rig.pass(Duration::from_secs(1));
    let devices = vec![device(CPU, TOTAL, hundredths.saturating_mul(HUNDREDTH))];
    let read = DevicesRead { devices, cards: CardsRead::Done, processor };
    let at = rig.now;
    rig.feed(AgentEvent::Read(DevicesSampled { read, at }))
}

fn landed_on_the_processor() -> Rig {
    let (mut rig, _) = named_on(vec![device(CPU, TOTAL, TOTAL)], weighing(500 * HUNDREDTH));
    rig.ask(1, waits(8, 1_000));
    rig.news(reader_at(CPU), loaded(2, &reading()));
    rig
}

#[test]
fn a_failed_reading_of_the_processors_memory_teaches_nothing_and_the_next_one_does() {
    let mut rig = landed_on_the_processor();
    processor_read(&mut rig, 1_000, SampleTaken::Missed);
    processor_read(&mut rig, 400, SampleTaken::Fresh);
    assert_eq!(taken(&mut rig), [600 * HUNDREDTH]);
}

#[test]
fn a_model_is_loaded_again_on_the_processor_whose_memory_is_no_longer_read_and_status_says_that_it_is_not() {
    let mut rig = landed_on_the_processor();
    processor_read(&mut rig, 500, SampleTaken::Fresh);
    rig.ask(1, waits(8, 0));
    rig.feed(AgentEvent::Ended { worker: reader_at(CPU), why: "it crashed".to_owned() });
    processor_read(&mut rig, 500, SampleTaken::Missed);
    let devices = vec![device(CPU, u64::MAX >> 1, u64::MAX >> 1)];
    let read = DevicesRead { devices, cards: CardsRead::Done, processor: SampleTaken::Unread };
    let at = rig.now;
    rig.feed(AgentEvent::Read(DevicesSampled { read, at }));
    assert!(asked(&mut rig, 100).contains(&load_order(reader_at(CPU), 2, &reading())));
    rig.news(reader_at(CPU), loaded(2, &reading()));
    assert_eq!(whys(&mut rig), [PROCESSOR_UNREAD]);
}

const PROCESSOR_UNREAD: &str = "the processor's memory could not be read, so nothing is kept free there";
const CARDS_SILENT: &str = "the cards are not read, and no model is loaded there until the graphics driver answers \
     again: the graphics driver did not answer in time";

fn beside_a_small_processor(free: u64) -> Vec<DeviceRead> {
    vec![device(CARD, TOTAL, free.saturating_mul(HUNDREDTH)), device(CPU, 1_000, 1_000)]
}

fn unplaced(least: &str, most: &str) -> String {
    format!(
        "the processor is too small for it: it takes at least {least}, and beyond the tenth kept free the processor \
         has {most}; {CARDS_SILENT}"
    )
}

fn outage(rig: &mut Rig, free: u64) -> Vec<AgentEffect> {
    let mut told = Vec::new();
    for cards in [CardsRead::Missed, unanswered(), unanswered()] {
        rig.pass(Duration::from_secs(1));
        let at = rig.now;
        told.extend(rig.feed(sampled(beside_a_small_processor(free), cards, at)));
        told.extend(rig.tick());
    }
    told
}

#[test]
fn a_model_that_only_a_card_can_run_is_unable_while_the_driver_does_not_answer_and_loaded_once_it_does() {
    let (mut rig, _) = named_on(beside_a_small_processor(1_000), weighing(500 * HUNDREDTH));
    outage(&mut rig, 1_000);
    assert_eq!(asked(&mut rig, 100), [unable(100, &unplaced("5.0 GB", "0.0 GB"))]);
    rig.pass(Duration::from_secs(1));
    rig.read(beside_a_small_processor(1_000));
    assert_eq!(asked(&mut rig, 101), [start(reader()), load_order(reader(), 2, &reading())]);
}

#[test]
fn a_model_that_the_processor_can_run_goes_there_while_the_driver_does_not_answer() {
    let both = || vec![device(CARD, TOTAL, TOTAL), device(CPU, TOTAL, TOTAL)];
    let (mut rig, _) = named_on(both(), weighing(500 * HUNDREDTH));
    for cards in [CardsRead::Missed, unanswered()] {
        rig.pass(Duration::from_secs(1));
        let at = rig.now;
        rig.feed(sampled(both(), cards, at));
    }
    assert!(asked(&mut rig, 100).contains(&load_order(reader_at(CPU), 2, &reading())));
}

#[test]
fn a_model_that_lies_on_a_card_stays_and_serves_while_the_driver_does_not_answer() {
    let (mut rig, _) = named_on(beside_a_small_processor(1_000), weighing(300 * HUNDREDTH));
    rig.ask(1, waits(8, 1_000));
    rig.news(reader(), loaded(2, &reading()));
    rig.pass(Duration::from_secs(1));
    rig.read(beside_a_small_processor(700));
    let told = outage(&mut rig, 50);
    assert!(!told.iter().any(|effect| matches!(effect, AgentEffect::Order { .. })), "{told:?}");
    assert_eq!(whys(&mut rig), [CARDS_SILENT.to_owned(), unplaced("3.0 GB", "0.0 GB")]);
    assert!(asked(&mut rig, 100).contains(&called(reader(), 1, 2, Lane::Bulk, crops())));
}

#[test]
fn what_keeps_a_model_from_every_card_is_told_though_the_driver_does_not_answer() {
    let (mut rig, _) = named_on(beside_a_small_processor(1_000), weighing(901 * HUNDREDTH));
    outage(&mut rig, 1_000);
    let small = |name: &str, most: &str| {
        format!(
            "{name} is too small for it: it takes at least 9.1 GB, and beyond the tenth kept free {name} has {most}"
        )
    };
    let why = [small("card 0", "9.0 GB"), small("the processor", "0.0 GB"), CARDS_SILENT.to_owned()].join("; ");
    assert_eq!(asked(&mut rig, 100), [unable(100, &why)]);
}
