use std::time::Duration;

use sift_agent::known::CardsRead;
use sift_agent::machine::AgentEffect;
use sift_core::time::Moment;
use sift_model::priced::{FormPriced, ModelPriced};
use sift_proto::agent::HostingStands;
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};

use crate::crowding::{embedder, nowhere_and_why, reader, unable};
use crate::folders::{loads, whys};
use crate::nowhere::{SECOND_CARD, asked, in_folder, named_on, one_card, reader_at, reading, weighing};
use crate::rig::{
    CARD, CPU, HUNDREDTH, LOAD, Lane, Rig, Tariff, called, crops, device, end, load_order, loaded, order, package,
    quoted, sampled, signed, start, waits,
};

const TOTAL: u64 = 1_000 * HUNDREDTH;
const PRICE: u64 = 800 * HUNDREDTH;
const PATIENCE: Duration = Duration::from_secs(5);
pub(crate) const GROWN: &str = "card 0 is too small for it: loaded there alone twice, it left less than the tenth kept free; end the \
     engine with `sift stop`, and its next call has it tried anew";
const HELD: &str = "card 0 has too little memory free for it: it is loaded once 6.0 GB are free there, with the \
     tenth that stays free, and 5.5 GB are now, counting what sift's own models hold";

fn free(rig: &mut Rig, bytes: u64) -> Vec<AgentEffect> {
    rig.pass(PATIENCE);
    rig.read(vec![device(CARD, TOTAL, bytes)])
}

fn put_out(rig: &mut Rig, left_free: u64) {
    rig.ask(1, waits(8, 1_000));
    rig.news(reader(), loaded(2, &reading()));
    let leaves = order(reader(), WorkerOrder::Unload { model: 2 });
    let told = free(rig, left_free);
    assert!(told.contains(&leaves), "{told:?}");
}

fn left(rig: &mut Rig) -> Vec<AgentEffect> {
    rig.news(reader(), WorkerNews::Unloaded { model: 2 })
}

fn out_at(during: u64) -> Rig {
    let (mut rig, _) = named_on(one_card(TOTAL), weighing(PRICE));
    put_out(&mut rig, during);
    assert_eq!(left(&mut rig), [end(reader())]);
    rig
}

fn again() -> [AgentEffect; 2] {
    [start(reader()), load_order(reader(), 2, &reading())]
}

fn short_again(rig: &mut Rig) {
    assert_eq!(free(rig, TOTAL), []);
    assert_eq!(rig.tick(), signed(again()));
    put_out(rig, 50 * HUNDREDTH);
    left(rig);
}

fn grown() -> (Rig, Vec<AgentEffect>) {
    let (mut rig, _) = named_on(one_card(TOTAL), weighing(PRICE));
    put_out(&mut rig, 50 * HUNDREDTH);
    left(&mut rig);
    short_again(&mut rig);
    let told = free(&mut rig, TOTAL);
    (rig, told)
}

#[test]
fn a_model_that_was_put_out_twice_as_short_when_alone_on_the_whole_device_is_unable_and_never_loaded_there_again() {
    let mut rig = out_at(50 * HUNDREDTH);
    short_again(&mut rig);
    assert_eq!(free(&mut rig, TOTAL), []);
    assert_eq!(asked(&mut rig, 101), [unable(101, GROWN)]);
    assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Out, GROWN.to_owned())]);
    assert_eq!((free(&mut rig, TOTAL), rig.tick()), (vec![], signed([])));
}

#[test]
fn a_model_whose_memory_was_not_back_at_the_first_reading_waits_and_is_loaded_once_more() {
    let held = HELD.replace("6.0", "9.5").replace("5.5", "9.0");
    let mut rig = out_at(50 * HUNDREDTH);
    assert_eq!(free(&mut rig, 900 * HUNDREDTH), []);
    assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Awaited, held)]);
    short_again(&mut rig);
    assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Out, GROWN.to_owned())]);
    assert_eq!((free(&mut rig, 900 * HUNDREDTH), rig.tick()), (vec![], signed([])));
}

#[test]
fn a_model_that_did_not_fit_beside_the_memory_of_other_programs_waits_until_they_free_it_and_is_loaded_once_more() {
    let (mut rig, _) = named_on(one_card(TOTAL), weighing(500 * HUNDREDTH));
    put_out(&mut rig, 50 * HUNDREDTH);
    left(&mut rig);
    assert_eq!(free(&mut rig, 550 * HUNDREDTH), []);
    assert_eq!(asked(&mut rig, 100), []);
    assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Awaited, HELD.to_owned())]);
    assert_eq!((free(&mut rig, 600 * HUNDREDTH - 1), rig.tick()), (vec![], signed([])));
    assert_eq!(free(&mut rig, TOTAL), []);
    assert_eq!(rig.tick(), signed(again()));
    let landed = rig.news(reader(), loaded(2, &reading()));
    assert!(landed.contains(&called(reader(), 1, 2, Lane::Bulk, crops())), "{landed:?}");
    assert_eq!((free(&mut rig, 500 * HUNDREDTH), nowhere_and_why(&mut rig)), (vec![], vec![]));
}

fn taken_from(rig: &mut Rig) -> Vec<AgentEffect> {
    let mut told = rig.news(reader(), loaded(2, &reading()));
    told.extend(free(rig, 20 * HUNDREDTH));
    assert!(told.contains(&order(reader(), WorkerOrder::Unload { model: 2 })), "{told:?}");
    told.extend(left(rig));
    told.extend(free(rig, TOTAL));
    told
}

#[test]
fn a_model_that_fits_is_told_as_too_large_once_two_stays_in_a_row_were_short_from_their_first_reading_until_named_anew()
{
    let (mut rig, _) = named_on(one_card(TOTAL), weighing(500 * HUNDREDTH));
    rig.ask(1, waits(8, 1_000));
    let once = taken_from(&mut rig);
    assert!(!once.contains(&unable(0, GROWN)), "{once:?}");
    assert_eq!(rig.tick(), signed(again()));
    let twice = taken_from(&mut rig);
    assert!(twice.contains(&unable(0, GROWN)), "{twice:?}");
    assert_eq!(asked(&mut rig, 100), [unable(100, GROWN)]);
    assert_eq!(rig.uses(1, 8, &reading()), again());
    rig.news(reader(), loaded(2, &reading()));
    assert_eq!((free(&mut rig, 500 * HUNDREDTH), nowhere_and_why(&mut rig)), (vec![], vec![]));
    assert_eq!(asked(&mut rig, 101), [called(reader(), 1, 2, Lane::Bulk, crops())]);
}

#[test]
fn a_model_that_landed_as_another_program_took_memory_is_loaded_again_once_that_program_has_quit() {
    let tariff = Tariff(Box::new(|package, device| {
        Ok(quoted(package, device, if package.kind == ModelKind::Embedding { 500 } else { 1_000 }, LOAD))
    }));
    let read = |rig: &mut Rig, bytes: u64| {
        rig.pass(PATIENCE);
        rig.read(vec![device(CARD, 8_000, bytes)])
    };
    let (mut rig, _) = named_on(one_card(8_000), tariff);
    rig.ask(1, waits(9, 1_000));
    rig.news(embedder(), loaded(1, &package(1, ModelKind::Embedding)));
    read(&mut rig, 7_500);
    rig.ask(1, waits(8, 1_000));
    rig.tick();
    rig.news(reader(), loaded(2, &reading()));
    assert_eq!(read(&mut rig, 200), [order(reader(), WorkerOrder::Unload { model: 2 })]);
    rig.ask(1, waits(9, 0));
    assert_eq!(rig.tick(), signed([order(embedder(), WorkerOrder::Unload { model: 1 })]));
    rig.news(embedder(), WorkerNews::Unloaded { model: 1 });
    left(&mut rig);
    let mut after = Vec::new();
    for _ in 0..2 {
        after.extend(read(&mut rig, 8_000));
        after.extend(rig.tick());
    }
    assert!(after.contains(&load_order(reader(), 2, &reading())), "{after:?}");
}

#[test]
fn a_model_that_did_not_fit_a_card_is_told_so_while_it_lies_on_the_processor() {
    let both = |bytes: u64| vec![device(CARD, TOTAL, bytes), device(CPU, 8 * TOTAL, 8 * TOTAL)];
    let read = |rig: &mut Rig, hundredths: u64| {
        rig.pass(PATIENCE);
        rig.read(both(hundredths * HUNDREDTH))
    };
    let (mut rig, _) = named_on(both(TOTAL), weighing(500 * HUNDREDTH));
    rig.ask(1, waits(8, 1_000));
    rig.news(reader(), loaded(2, &reading()));
    read(&mut rig, 50);
    left(&mut rig);
    rig.tick();
    rig.news(reader_at(CPU), loaded(2, &reading()));
    read(&mut rig, 550);
    assert_eq!(whys(&mut rig), [HELD]);
}

#[test]
fn a_model_that_did_not_fit_a_device_takes_calls_again_once_that_device_has_more_memory() {
    let (mut rig, _) = grown();
    rig.read(one_card(1_050 * HUNDREDTH - 1));
    assert_eq!(asked(&mut rig, 101), [unable(101, GROWN)]);
    rig.read(one_card(1_050 * HUNDREDTH));
    assert_eq!(asked(&mut rig, 102), []);
    assert_eq!(rig.tick(), signed(again()));
}

#[test]
fn a_model_priced_at_the_most_a_device_can_give_that_did_not_fit_there_is_unable() {
    let (mut rig, _) = named_on(one_card(TOTAL), weighing(900 * HUNDREDTH));
    put_out(&mut rig, 50 * HUNDREDTH);
    left(&mut rig);
    short_again(&mut rig);
    assert_eq!(asked(&mut rig, 100), [unable(100, GROWN)]);
}

#[test]
fn a_model_that_did_not_fit_one_card_is_loaded_once_another_comes() {
    let (mut rig, _) = grown();
    let second = reader_at(SECOND_CARD);
    let both = vec![device(CARD, TOTAL, TOTAL), device(SECOND_CARD, TOTAL, TOTAL)];
    assert_eq!(rig.read(both), [start(second), load_order(second, 2, &reading())]);
}

#[test]
fn a_model_that_was_confirmed_as_too_large_for_one_card_is_told_so_while_it_lies_on_another() {
    let (mut rig, _) = grown();
    let second = reader_at(SECOND_CARD);
    rig.read(vec![device(CARD, TOTAL, TOTAL), device(SECOND_CARD, TOTAL, TOTAL)]);
    rig.news(second, loaded(2, &reading()));
    assert_eq!(whys(&mut rig), [GROWN]);
}

#[test]
fn a_model_that_did_not_fit_is_tried_anew_once_it_is_named_anew_from_any_folder() {
    for package in [reading(), in_folder("elsewhere")] {
        let (mut rig, _) = grown();
        assert_eq!(rig.uses(1, 8, &package), [start(reader()), load_order(reader(), 2, &package)]);
    }
}

#[test]
fn a_model_named_anew_while_it_leaves_is_loaded_again_as_soon_as_it_has_left() {
    for package in [reading(), in_folder("elsewhere")] {
        let (mut rig, _) = named_on(one_card(TOTAL), weighing(PRICE));
        put_out(&mut rig, 50 * HUNDREDTH);
        rig.uses(1, 8, &package);
        left(&mut rig);
        free(&mut rig, TOTAL);
        assert_eq!(rig.tick(), signed([start(reader()), load_order(reader(), 2, &package)]));
    }
}

fn in_two_sizes(small: u64, large: u64) -> Tariff {
    Tariff(Box::new(move |package, device| {
        let whole = quoted(package, device, large, LOAD);
        let lesser = whole.forms.iter().map(|form| FormPriced { size: 2, bytes: small, each: 1e-3, ..form.clone() });
        Ok(ModelPriced { forms: lesser.chain(whole.forms.clone()).collect(), withheld: None })
    }))
}

fn large_and_small() -> Tariff {
    in_two_sizes(400 * HUNDREDTH, PRICE)
}

#[test]
fn a_model_whose_small_form_did_not_fit_twice_is_unable_where_the_large_one_is_told_as_larger_than_the_device() {
    let (mut rig, _) = named_on(one_card(TOTAL), in_two_sizes(300 * HUNDREDTH, 901 * HUNDREDTH));
    put_out(&mut rig, 50 * HUNDREDTH);
    left(&mut rig);
    free(&mut rig, TOTAL);
    rig.tick();
    put_out(&mut rig, 50 * HUNDREDTH);
    left(&mut rig);
    assert_eq!(asked(&mut rig, 100), [unable(100, GROWN)]);
}

#[test]
fn a_model_whose_large_form_did_not_fit_is_loaded_in_its_small_one_and_is_told_what_that_one_lacks() {
    let (mut rig, _) = named_on(one_card(TOTAL), large_and_small());
    put_out(&mut rig, 50 * HUNDREDTH);
    left(&mut rig);
    short_again(&mut rig);
    free(&mut rig, TOTAL);
    let sizes: Vec<u32> = loads(rig.tick()).into_iter().map(|load| load.size).collect();
    assert_eq!(sizes, [2]);
    rig.news(reader(), loaded(2, &reading()));
    free(&mut rig, 50 * HUNDREDTH);
    left(&mut rig);
    free(&mut rig, 550 * HUNDREDTH);
    assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Awaited, HELD.to_owned())]);
}

#[test]
fn a_model_with_two_forms_that_were_noted_is_told_what_the_one_that_comes_back_first_needs() {
    let (mut rig, _) = named_on(one_card(TOTAL), large_and_small());
    put_out(&mut rig, 90 * HUNDREDTH);
    left(&mut rig);
    free(&mut rig, 700 * HUNDREDTH);
    rig.tick();
    rig.news(reader(), loaded(2, &reading()));
    free(&mut rig, 0);
    left(&mut rig);
    free(&mut rig, 650 * HUNDREDTH);
    let first = HELD.replace("6.0", "7.0").replace("5.5", "6.5");
    assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Awaited, first)]);
}

#[test]
fn a_reading_sampled_before_a_model_had_left_does_not_say_what_the_device_had_without_it() {
    let mut rig = out_at(50 * HUNDREDTH);
    let before = Moment::at(rig.now.nanos().saturating_sub(1));
    let stale = sampled(vec![device(CARD, TOTAL, 600 * HUNDREDTH)], CardsRead::Done, before);
    rig.feed(stale);
    let held = HELD.replace("6.0", "9.5").replace("5.5", "9.0");
    free(&mut rig, 900 * HUNDREDTH);
    assert_eq!(nowhere_and_why(&mut rig), [(HostingStands::Awaited, held)]);
}
