use std::collections::BTreeSet;
use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::hosting::{DeviceId, DevicePlace, Hosting};
use sift_plan::planner::Reason;
use sift_plan::prices::{Price, Prices};

use crate::world::{Truth, World, came, group_of, offer};
use crate::{GB, RANKING, TEXT, card, on};

const PROCESSOR: DeviceId = DeviceId { machine: 0, place: DevicePlace::Processor };
const ON_CARD: Hosting = on(TEXT, card(0));
const ON_PROCESSOR: Hosting = on(TEXT, PROCESSOR);
const EXPECTED: Duration = Duration::from_millis(6_600);
const PROCESSOR_LOAD: Duration = Duration::from_millis(9_200);
const STAY: Duration = Duration::from_mins(5);
const FORM: u32 = 8;

struct Offer {
    hosting: Hosting,
    gigabytes: u64,
    a_second: f64,
    told: Duration,
    takes: Duration,
}

fn offered(world: &mut World, one: &Offer) {
    let Offer { hosting, gigabytes, a_second, told, takes } = *one;
    let bytes = gigabytes.saturating_mul(GB);
    let price = Price { size: FORM, bytes, each: a_second.recip(), built: true };
    let group = group_of(hosting.model);
    let prices =
        Prices { group, searched: group == group_of(TEXT), sizes: vec![price], load: told, build: Duration::ZERO };
    offer(world, hosting, vec![Truth { size: FORM, bytes, a_second, load: takes }], prices);
}

const fn text_on_the_card(takes: Duration) -> Offer {
    Offer { hosting: ON_CARD, gigabytes: 5, a_second: 377_000.0, told: EXPECTED, takes }
}

const fn text_on_the_processor(gigabytes: u64) -> Offer {
    Offer { hosting: ON_PROCESSOR, gigabytes, a_second: 1_119.0, told: PROCESSOR_LOAD, takes: PROCESSOR_LOAD }
}

fn machine() -> World {
    let mut world = World::new(1).device(card(0), 24 * GB).device(PROCESSOR, 64 * GB);
    offered(&mut world, &text_on_the_card(EXPECTED));
    offered(&mut world, &text_on_the_processor(2));
    world
}

fn assert_answered(world: &World, after: &[f64]) {
    let near = |(took, wanted): (&Duration, &f64)| (0.0..=0.6).contains(&(took.as_secs_f64() - wanted));
    let found = &world.told.searched;
    assert!(found.len() == after.len() && found.iter().zip(after).all(near), "{found:?} are not just past {after:?}");
}

fn lying(world: &World) -> Vec<Hosting> {
    world.ready.keys().copied().collect()
}

const RANKING_ON_CARD: Hosting = on(RANKING, card(0));
const RANKING_ON_PROCESSOR: Hosting = on(RANKING, PROCESSOR);

fn both_on_the_card(world: &mut World, takes: Duration) {
    offered(world, &text_on_the_card(takes));
    offered(world, &Offer { hosting: RANKING_ON_CARD, ..text_on_the_card(takes) });
}

fn both_on_the_processor(world: &mut World) {
    offered(world, &text_on_the_processor(2));
    offered(world, &Offer { hosting: RANKING_ON_PROCESSOR, ..text_on_the_processor(2) });
}

fn machine_for_searches() -> World {
    let mut world = World::new(1).device(card(0), 24 * GB).device(PROCESSOR, 64 * GB);
    both_on_the_card(&mut world, EXPECTED);
    both_on_the_processor(&mut world);
    world
}

fn search(world: &mut World, stay: Duration) {
    world.search(TEXT, stay);
    world.search(RANKING, stay);
}

fn loads_since(world: &World, before: usize) -> &[Hosting] {
    world.told.loads.get(before..).unwrap_or_default()
}

#[test]
fn every_search_from_idle_goes_to_the_card_however_long_a_load_there_once_took_and_loads_each_model_once() {
    let mut world = World::new(1).device(PROCESSOR, 64 * GB);
    let (brief, quick) = (Duration::from_secs(1), Duration::from_millis(2_500));
    for hosting in [ON_PROCESSOR, RANKING_ON_PROCESSOR] {
        offered(&mut world, &Offer { hosting, takes: quick, ..text_on_the_processor(2) });
    }
    search(&mut world, brief);
    world.run(Duration::from_mins(1));
    assert_eq!(world.told.loads, [ON_PROCESSOR, RANKING_ON_PROCESSOR]);
    came(&mut world, card(0), 24 * GB);
    for takes in [2_000, 12_000, 30_000, 2_000] {
        let before = world.told.loads.len();
        both_on_the_card(&mut world, Duration::from_millis(takes));
        search(&mut world, brief);
        world.run(Duration::from_secs(90));
        assert_eq!(loads_since(&world, before), [ON_CARD, RANKING_ON_CARD], "{takes} ms");
        assert_eq!(lying(&world), [], "{takes} ms");
    }
}

#[test]
fn two_cards_with_work_for_both_hold_the_model_twice_and_a_search_alone_does_not() {
    let there = on(TEXT, card(1));
    for (units, lies) in [(20_000_000, vec![ON_CARD, there]), (0, vec![ON_CARD])] {
        let mut world = World::new(1).device(card(0), 24 * GB).device(card(1), 24 * GB);
        offered(&mut world, &text_on_the_card(EXPECTED));
        offered(&mut world, &Offer { hosting: there, ..text_on_the_card(EXPECTED) });
        world.work(TEXT, units, 1.0);
        world.search(TEXT, STAY);
        world.run(Duration::from_secs(20));
        assert_eq!((world.told.loads.len(), lying(&world)), (lies.len(), lies));
    }
}

#[test]
fn a_card_that_proved_slower_at_running_a_model_leaves_the_processor_its_place() {
    let mut world = World::new(1).device(PROCESSOR, 64 * GB);
    offered(&mut world, &text_on_the_processor(2));
    world.work(TEXT, 20_000, 1.0);
    world.run(Duration::from_mins(1));
    came(&mut world, card(0), 24 * GB);
    let bytes = 5 * GB;
    let price = Price { size: FORM, bytes, each: 377_000.0_f64.recip(), built: true };
    let (group, sizes) = (group_of(TEXT), vec![price]);
    let prices = Prices { group, searched: true, sizes, load: EXPECTED, build: Duration::ZERO };
    offer(&mut world, ON_CARD, vec![Truth { size: FORM, bytes, a_second: 100.0, load: EXPECTED }], prices);
    world.work(TEXT, 2_000_000, 1.0);
    world.run(Duration::from_mins(5));
    assert_eq!(world.told.loads, [ON_PROCESSOR, ON_CARD, ON_PROCESSOR]);
}

#[test]
fn a_load_that_takes_a_little_longer_than_expected_is_not_ordered_again_on_a_like_card() {
    let mut world = World::new(1).device(card(0), 24 * GB).device(card(1), 24 * GB);
    let slower = text_on_the_card(Duration::from_secs(8));
    offered(&mut world, &slower);
    offered(&mut world, &Offer { hosting: on(TEXT, card(1)), ..slower });
    world.search(TEXT, STAY);
    world.run(Duration::from_mins(1));
    assert_answered(&world, &[8.0]);
    assert_eq!((world.told.loads.as_slice(), lying(&world)), (&[ON_CARD][..], vec![ON_CARD]));
}

fn failed_after(world: &World) -> Vec<u64> {
    world.told.failed.iter().map(|(at, _)| at.since(Moment::at(0)).as_secs()).collect()
}

#[test]
fn a_search_whose_card_hangs_is_answered_by_the_processor_and_later_searches_are_too_while_the_card_is_tried_again() {
    let mut world = machine_for_searches();
    world.hangs = BTreeSet::from([ON_CARD, RANKING_ON_CARD]);
    search(&mut world, STAY);
    world.run(Duration::from_mins(1));
    assert_answered(&world, &[19.4, 29.4]);
    assert_eq!((failed_after(&world), lying(&world)), (vec![10, 20], vec![ON_PROCESSOR, RANKING_ON_PROCESSOR]));
    let before = world.told.loads.len();
    search(&mut world, STAY);
    world.run(Duration::from_mins(1));
    assert_answered(&world, &[19.4, 29.4, 0.2, 0.4]);
    assert!(loads_since(&world, before).contains(&ON_CARD), "{:?}", world.told.loads);
    assert_eq!(lying(&world), [ON_PROCESSOR, RANKING_ON_PROCESSOR]);
}

#[test]
fn once_a_card_that_hung_loads_again_the_next_search_brings_the_models_back_and_the_processor_serves_until_then() {
    let mut world = machine_for_searches();
    world.hangs = BTreeSet::from([ON_CARD, RANKING_ON_CARD]);
    search(&mut world, STAY);
    world.run(Duration::from_mins(1));
    world.hangs.clear();
    search(&mut world, STAY);
    world.run(Duration::from_mins(1));
    assert_answered(&world, &[19.4, 29.4, 0.2, 0.4]);
    assert_eq!(lying(&world), [ON_CARD, RANKING_ON_CARD]);
    let left: Vec<Hosting> = world.told.unloads.iter().map(|(hosting, _)| *hosting).collect();
    assert_eq!(left, [ON_PROCESSOR, RANKING_ON_PROCESSOR]);
}

#[test]
fn work_whose_card_hangs_is_done_by_the_processor_and_the_card_is_tried_after_pauses_that_double_to_the_longest() {
    let mut world = machine();
    world.hangs.insert(ON_CARD);
    world.work(TEXT, 1_100_000, 1.0);
    world.run(Duration::from_mins(18));
    let near = |(found, wanted): (&u64, u64)| found.abs_diff(wanted) <= 2;
    let (found, wanted) = (failed_after(&world), [10, 30, 60, 110, 200, 370, 680, 990]);
    assert!(found.len() == wanted.len() && found.iter().zip(wanted).all(near), "{found:?} is not near {wanted:?}");
    assert_eq!((world.told.done.get(&TEXT), world.waiting(TEXT)), (Some(&1_100_000), 0));
    let on_processor = world.told.loads.iter().filter(|hosting| **hosting == ON_PROCESSOR).count();
    assert_eq!((on_processor, world.told.unloads.contains(&(ON_PROCESSOR, Reason::Rest))), (1, true));
}

#[test]
fn of_two_cards_the_other_takes_the_model_of_the_one_that_hangs() {
    let there = on(TEXT, card(1));
    let mut world = World::new(1).device(card(0), 24 * GB).device(card(1), 24 * GB);
    offered(&mut world, &text_on_the_card(EXPECTED));
    offered(&mut world, &Offer { hosting: there, told: PROCESSOR_LOAD, ..text_on_the_card(EXPECTED) });
    world.hangs.insert(ON_CARD);
    world.search(TEXT, STAY);
    world.run(Duration::from_mins(1));
    assert_answered(&world, &[16.6]);
    assert_eq!((world.told.loads.as_slice(), lying(&world)), (&[ON_CARD, there][..], vec![there]));
}
