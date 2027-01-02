use std::time::Duration;

use sift_plan::hosting::{DeviceId, DevicePlace, Hosting, ModelGroup, ModelId};
use sift_plan::ledger::FormRoom;
use sift_plan::lodgings::Supply;
use sift_plan::planner::{FormAt, Happening, Planner, Reason, Reasoned, form_room};
use sift_plan::prices::{Price, Prices};
use sift_plan::reckoning::Directive;

use crate::card;
use crate::marks::barred;
use crate::weighing::{LOAD, TOTAL, after, directed, gone, held, owes, priced, reads, weights};

const SEARCHED: u32 = 1;
const PAGE: u32 = 2;
const READING: u32 = 3;
const SEARCHED_BYTES: u64 = 300;
const PAGE_BYTES: u64 = 200;
const READING_BYTES: u64 = 300;
const PAGES: u64 = 10;
const CROPS: u64 = 10_000;

const fn load(model: u32) -> Directive {
    Directive::Load { hosting: held(model), size: 1 }
}

const fn unload(model: u32) -> Directive {
    Directive::Unload { hosting: held(model) }
}

fn of_search(planner: &mut Planner, model: u32, bytes: u64) {
    let sizes = vec![Price { size: 1, bytes, each: 1e-3, built: true }];
    let prices = Prices { group: ModelGroup(model), searched: true, sizes, load: LOAD, build: Duration::ZERO };
    planner.supply(after(0), Supply::Priced { hosting: held(model), prices });
}

fn searched(planner: &mut Planner, second: u64) {
    planner.hear(after(second), Happening::Sought { model: ModelId(SEARCHED), stay: Duration::from_hours(1) });
}

fn lands(planner: &mut Planner, model: u32, free: u64, second: u64) {
    planner.hear(after(second), Happening::Loaded { hosting: held(model) });
    reads(planner, free, after(second));
    planner
        .hear(after(second), Happening::Ran { hosting: held(model), units: 1, took: Some(Duration::from_millis(1)) });
}

fn kept_model_beside(told: &[u64]) -> Planner {
    let mut planner = priced(&[&[SEARCHED_BYTES], told].concat());
    planner.supply(after(0), Supply::Unpriced { hosting: held(SEARCHED) });
    of_search(&mut planner, SEARCHED, SEARCHED_BYTES);
    searched(&mut planner, 0);
    assert_eq!(directed(&mut planner, after(0)), [load(SEARCHED)]);
    lands(&mut planner, SEARCHED, TOTAL - SEARCHED_BYTES, 1);
    searched(&mut planner, 1);
    planner
}

fn page_beside_a_kept_model(told: &[u64], free: u64) -> Planner {
    let mut planner = kept_model_beside(told);
    owes(&mut planner, PAGE, PAGES, after(1));
    assert_eq!(directed(&mut planner, after(1)), [load(PAGE)]);
    lands(&mut planner, PAGE, free, 2);
    planner
}

fn page_room(planner: &Planner, second: u64) -> FormRoom {
    form_room(planner, FormAt { hosting: held(PAGE), size: 1 }, after(second))
}

fn put_out_as_short(planner: &mut Planner, second: u64) {
    reads(planner, 50, after(second));
    assert_eq!(directed(planner, after(second)), [unload(PAGE)]);
    gone(planner, PAGE, after(second));
}

fn noted_beside_a_kept_model() -> Planner {
    let mut planner = page_beside_a_kept_model(&[PAGE_BYTES], 50);
    put_out_as_short(&mut planner, 4);
    reads(&mut planner, 250, after(5));
    searched(&mut planner, 5);
    assert_eq!((directed(&mut planner, after(5)), page_room(&planner, 5)), (vec![], barred(300, 250)));
    planner
}

fn asked_alone_beside_a_kept_model() -> Planner {
    let mut planner = page_beside_a_kept_model(&[PAGE_BYTES, READING_BYTES], 500);
    owes(&mut planner, READING, CROPS, after(2));
    assert_eq!(directed(&mut planner, after(2)), [load(READING)]);
    lands(&mut planner, READING, 200, 3);
    put_out_as_short(&mut planner, 4);
    reads(&mut planner, 250, after(5));
    searched(&mut planner, 5);
    owes(&mut planner, READING, 0, after(5));
    assert_eq!(directed(&mut planner, after(5)), [unload(READING)]);
    assert_eq!(weights(&planner), [SEARCHED_BYTES, 850 - 100 - SEARCHED_BYTES, READING_BYTES]);
    gone(&mut planner, READING, after(6));
    reads(&mut planner, 550, after(6));
    searched(&mut planner, 6);
    planner
}

#[test]
fn a_page_model_put_out_as_short_beside_another_comes_back_beside_the_model_of_searches_that_go_on() {
    let mut planner = asked_alone_beside_a_kept_model();
    assert_eq!(directed(&mut planner, after(6)), [load(PAGE)]);
}

#[test]
fn a_page_model_that_was_short_beside_the_model_of_searches_alone_comes_back_once_what_was_missing_is_free() {
    let planner = noted_beside_a_kept_model();
    for (free, room, asked) in [(299, barred(300, 299), vec![]), (300, FormRoom::Enough, vec![load(PAGE)])] {
        let mut later = planner.clone();
        reads(&mut later, free, after(6));
        searched(&mut later, 6);
        assert_eq!((directed(&mut later, after(6)), page_room(&later, 6)), (asked, room));
    }
}

#[test]
fn a_page_model_twice_short_beside_the_model_of_searches_alone_waits_until_that_has_left_or_more_is_free() {
    let mut planner = noted_beside_a_kept_model();
    reads(&mut planner, 500, after(6));
    assert_eq!(directed(&mut planner, after(6)), [load(PAGE)]);
    lands(&mut planner, PAGE, 60, 7);
    put_out_as_short(&mut planner, 8);
    reads(&mut planner, 549, after(9));
    searched(&mut planner, 9);
    assert_eq!((directed(&mut planner, after(9)), page_room(&planner, 9)), (vec![], barred(550, 549)));
    let mut freer = planner.clone();
    reads(&mut freer, 550, after(10));
    assert_eq!(directed(&mut freer, after(10)), [load(PAGE)]);
    planner.hear(after(10), Happening::Unsought { model: ModelId(SEARCHED) });
    assert_eq!(directed(&mut planner, after(10)), []);
    reads(&mut planner, 500, after(11));
    assert_eq!(directed(&mut planner, after(11)), [unload(SEARCHED)]);
    gone(&mut planner, SEARCHED, after(12));
    reads(&mut planner, 800, after(12));
    assert_eq!(directed(&mut planner, after(12)), [load(PAGE)]);
}

fn refused(planner: &mut Planner, second: u64) {
    planner.hear(after(second), Happening::Unloaded { hosting: held(PAGE) });
    planner.supply(after(second), Supply::Crowded { hosting: held(PAGE), size: 1 });
}

fn refused_twice(planner: &mut Planner, first: u64) {
    for second in [first, first.saturating_add(3)] {
        assert_eq!(directed(planner, after(second)), [load(PAGE)], "one refusal may be another program's doing");
        refused(planner, second.saturating_add(1));
        reads(planner, 600, after(second.saturating_add(2)));
    }
}

#[test]
fn a_page_model_refused_twice_in_a_row_beside_the_model_of_searches_alone_needs_more_memory_than_was_free() {
    let mut new = kept_model_beside(&[PAGE_BYTES]);
    owes(&mut new, PAGE, PAGES, after(1));
    for mut planner in [new, asked_alone_beside_a_kept_model()] {
        reads(&mut planner, 600, after(6));
        refused_twice(&mut planner, 6);
        for (free, asked) in [(600, vec![]), (601, vec![load(PAGE)])] {
            let mut later = planner.clone();
            reads(&mut later, free, after(14));
            assert_eq!(directed(&mut later, after(14)), asked, "{free} free");
        }
    }
}

#[test]
fn a_page_model_refused_beside_another_one_is_asked_for_alone_beside_the_model_of_searches() {
    let mut planner = kept_model_beside(&[PAGE_BYTES, READING_BYTES]);
    owes(&mut planner, READING, 1, after(1));
    assert_eq!(directed(&mut planner, after(1)), [load(READING)]);
    lands(&mut planner, READING, 400, 2);
    owes(&mut planner, PAGE, PAGES, after(2));
    assert_eq!(directed(&mut planner, after(2)), [load(PAGE)]);
    refused(&mut planner, 3);
    reads(&mut planner, 400, after(4));
    owes(&mut planner, READING, 0, after(4));
    searched(&mut planner, 4);
    assert_eq!(directed(&mut planner, after(4)), [unload(READING)]);
    gone(&mut planner, READING, after(5));
    reads(&mut planner, 700, after(5));
    assert_eq!(directed(&mut planner, after(5)), [load(PAGE)]);
    assert_eq!(weights(&planner), [SEARCHED_BYTES, 401, READING_BYTES]);
}

#[test]
fn a_model_of_another_search_that_was_short_beside_a_kept_one_is_asked_for_with_the_whole_device() {
    let mut planner = kept_model_beside(&[PAGE_BYTES]);
    of_search(&mut planner, PAGE, PAGE_BYTES);
    owes(&mut planner, PAGE, PAGES, after(1));
    assert_eq!(directed(&mut planner, after(1)), [load(PAGE)]);
    lands(&mut planner, PAGE, 500, 2);
    put_out_as_short(&mut planner, 4);
    reads(&mut planner, 300, after(5));
    planner.direct(after(5));
    assert_eq!(weights(&planner), [SEARCHED_BYTES, 300 + SEARCHED_BYTES - 100]);
}

#[test]
fn a_weight_that_does_not_fit_beside_the_model_of_searches_is_not_believed_and_the_price_holds_again() {
    let mut planner = page_beside_a_kept_model(&[PAGE_BYTES], 250);
    gone(&mut planner, PAGE, after(3));
    for (free, price, second) in [(700, 450, 4), (550, 450, 5), (549, PAGE_BYTES, 6)] {
        reads(&mut planner, free, after(second));
        searched(&mut planner, second);
        let mut later = planner.clone();
        assert_eq!(directed(&mut later, after(second)), [load(PAGE)]);
        assert_eq!(weights(&later), [SEARCHED_BYTES, price], "{free} free");
        owes(&mut planner, PAGE, 0, after(second));
        planner.direct(after(second));
        owes(&mut planner, PAGE, PAGES, after(second));
    }
}

#[test]
fn a_page_model_that_lost_a_call_to_a_shortage_beside_the_model_of_searches_alone_is_noted() {
    let mut planner = page_beside_a_kept_model(&[PAGE_BYTES], 500);
    reads(&mut planner, 50, after(3));
    reads(&mut planner, 500, after(4));
    planner.supply(after(4), Supply::Strained { hosting: held(PAGE) });
    planner.hear(after(4), Happening::Unloaded { hosting: held(PAGE) });
    reads(&mut planner, 250, after(5));
    assert_eq!(page_room(&planner, 5), barred(300, 250));
}

#[test]
fn a_model_of_searches_bears_a_shortage_while_a_page_model_lands_beside_it_and_that_one_leaves_after_a_call() {
    let mut planner = kept_model_beside(&[PAGE_BYTES]);
    owes(&mut planner, PAGE, PAGES, after(1));
    assert_eq!(directed(&mut planner, after(1)), [load(PAGE)]);
    reads(&mut planner, 50, after(2));
    assert_eq!(directed(&mut planner, after(2)), [], "it loads");
    planner.hear(after(3), Happening::Loaded { hosting: held(PAGE) });
    reads(&mut planner, 50, after(3));
    assert_eq!(directed(&mut planner, after(3)), [], "it is owed its first call");
    planner.hear(after(3), Happening::Ran { hosting: held(PAGE), units: 1, took: Some(Duration::from_millis(1)) });
    assert_eq!(directed(&mut planner, after(3)), [unload(PAGE)]);
    gone(&mut planner, PAGE, after(4));
    reads(&mut planner, 50, after(4));
    assert_eq!(directed(&mut planner, after(4)), [unload(SEARCHED)], "nothing else is left to put out");
}

#[test]
fn a_model_of_searches_leaves_a_device_that_is_short_while_the_model_of_another_search_lands_there() {
    let mut planner = kept_model_beside(&[PAGE_BYTES]);
    of_search(&mut planner, PAGE, PAGE_BYTES);
    owes(&mut planner, PAGE, PAGES, after(1));
    assert_eq!(directed(&mut planner, after(1)), [load(PAGE)]);
    reads(&mut planner, 50, after(2));
    assert_eq!(directed(&mut planner, after(2)), [unload(SEARCHED)]);
}

const LIGHT: u32 = 1;
const WAITING: u32 = 2;
const IDLE: u32 = 3;

fn beside_one_weighed_too_light(told: u64) -> Planner {
    let mut planner = priced(&[200, told]);
    reads(&mut planner, 700, after(0));
    weighed_too_light(&mut planner);
    planner
}

fn weighed_too_light(planner: &mut Planner) {
    owes(planner, LIGHT, 1, after(0));
    assert_eq!(directed(planner, after(0)), [load(LIGHT)]);
    lands(planner, LIGHT, 600, 1);
    owes(planner, LIGHT, 0, after(1));
    owes(planner, WAITING, PAGES, after(1));
    assert_eq!(weights(planner).first(), Some(&100), "another program gave back what the model took");
}

#[test]
fn a_model_that_nothing_waits_for_leaves_where_work_would_fit_were_it_as_heavy_as_it_was_told() {
    let mut planner = beside_one_weighed_too_light(700);
    let rests = Reasoned { directive: unload(LIGHT), reason: Reason::Rest };
    assert_eq!(planner.direct(after(1)), [rests]);
    gone(&mut planner, LIGHT, after(2));
    reads(&mut planner, 800, after(2));
    assert_eq!(directed(&mut planner, after(2)), [load(WAITING)]);
}

#[test]
fn a_model_that_nothing_waits_for_stays_where_its_leaving_would_make_no_room_or_none_is_needed() {
    assert_eq!(directed(&mut beside_one_weighed_too_light(701), after(1)), [], "too heavy even then");
    let mut small = beside_one_weighed_too_light(500);
    assert_eq!(directed(&mut small, after(1)), [load(WAITING)], "it fits beside it");
    let mut done = beside_one_weighed_too_light(700);
    owes(&mut done, WAITING, 0, after(1));
    assert_eq!(directed(&mut done, after(1)), [], "nothing waits");
    let mut at_work = beside_one_weighed_too_light(700);
    owes(&mut at_work, LIGHT, 1, after(1));
    assert_eq!(directed(&mut at_work, after(1)), [], "it has work of its own");
    let mut engaged = beside_one_weighed_too_light(700);
    engaged.hear(after(1), Happening::Began { hosting: held(LIGHT) });
    assert_eq!(directed(&mut engaged, after(1)), [], "it runs a call");
}

fn priced_at(planner: &mut Planner, model: u32, bytes: u64, device: DeviceId) -> Hosting {
    let hosting = Hosting { model: ModelId(model), device };
    let sizes = vec![Price { size: 1, bytes, each: 1e-3, built: true }];
    let prices = Prices { group: ModelGroup(0), searched: false, sizes, load: LOAD, build: Duration::ZERO };
    planner.supply(after(0), Supply::Came { device, total: TOTAL });
    planner.supply(after(0), Supply::Priced { hosting, prices });
    hosting
}

#[test]
fn work_that_has_a_card_asks_for_no_room_on_another_and_work_on_the_processor_does() {
    let with_a_copy_on = |place: DeviceId| {
        let mut planner = priced(&[200, 700]);
        let there = priced_at(&mut planner, WAITING, 700, place);
        planner.supply(after(0), Supply::Read { device: place, free: TOTAL });
        reads(&mut planner, 700, after(0));
        owes(&mut planner, WAITING, PAGES, after(0));
        assert_eq!(directed(&mut planner, after(0)), [Directive::Load { hosting: there, size: 1 }]);
        planner.hear(after(0), Happening::Loaded { hosting: there });
        planner.supply(after(0), Supply::Read { device: place, free: 300 });
        weighed_too_light(&mut planner);
        directed(&mut planner, after(1))
    };
    assert_eq!(with_a_copy_on(card(1)), []);
    assert_eq!(with_a_copy_on(DeviceId { machine: 0, place: DevicePlace::Processor }), [unload(LIGHT)]);
}

#[test]
fn a_model_that_nothing_waits_for_stays_where_only_one_at_work_was_weighed_too_light() {
    let mut planner = priced(&[200, 700, 100]);
    reads(&mut planner, 700, after(0));
    weighed_too_light(&mut planner);
    owes(&mut planner, WAITING, 0, after(1));
    owes(&mut planner, LIGHT, PAGES, after(1));
    owes(&mut planner, IDLE, 1, after(1));
    assert_eq!(directed(&mut planner, after(1)), [load(IDLE)]);
    lands(&mut planner, IDLE, 500, 2);
    owes(&mut planner, IDLE, 0, after(2));
    owes(&mut planner, WAITING, PAGES, after(2));
    assert_eq!(directed(&mut planner, after(2)), []);
    owes(&mut planner, LIGHT, 0, after(3));
    assert_eq!(directed(&mut planner, after(3)), [unload(LIGHT), unload(IDLE)]);
}

#[test]
fn a_model_that_nothing_waits_for_stays_where_one_was_weighed_too_light_on_another_device() {
    let mut planner = priced(&[TOTAL, 750, 100]);
    let elsewhere = priced_at(&mut planner, LIGHT, 200, card(1));
    reads(&mut planner, 800, after(0));
    planner.supply(after(0), Supply::Read { device: card(1), free: 700 });
    owes(&mut planner, LIGHT, 1, after(0));
    owes(&mut planner, IDLE, 1, after(0));
    let ordered = directed(&mut planner, after(0));
    assert_eq!(ordered, [Directive::Load { hosting: elsewhere, size: 1 }, load(IDLE)]);
    planner.hear(after(1), Happening::Loaded { hosting: elsewhere });
    planner.supply(after(1), Supply::Read { device: card(1), free: 600 });
    lands(&mut planner, IDLE, 700, 1);
    for (model, units) in [(LIGHT, 0), (IDLE, 0), (WAITING, PAGES)] {
        owes(&mut planner, model, units, after(1));
    }
    assert_eq!(directed(&mut planner, after(1)), []);
}

#[test]
fn what_a_stay_keeps_counts_when_it_is_asked_whether_work_would_fit_without_a_model_that_nothing_waits_for() {
    let beside_a_kept_one = |told: u64| {
        let mut planner = kept_model_beside(&[200, told]);
        reads(&mut planner, 600, after(1));
        owes(&mut planner, PAGE, 1, after(1));
        assert_eq!(directed(&mut planner, after(1)), [load(PAGE)]);
        lands(&mut planner, PAGE, 500, 2);
        owes(&mut planner, PAGE, 0, after(2));
        owes(&mut planner, READING, CROPS, after(2));
        directed(&mut planner, after(2))
    };
    assert_eq!([beside_a_kept_one(600), beside_a_kept_one(601)], [vec![unload(PAGE)], vec![]]);
}

#[test]
fn work_that_fits_in_a_smaller_form_puts_no_idle_model_out_for_a_larger_one() {
    let mut planner = beside_one_weighed_too_light(700);
    let form = |size, bytes| Price { size, bytes, each: 1e-3, built: true };
    let sizes = vec![form(1, 500), form(2, 700)];
    let prices = Prices { group: ModelGroup(0), searched: false, sizes, load: LOAD, build: Duration::ZERO };
    planner.supply(after(1), Supply::Priced { hosting: held(WAITING), prices });
    assert_eq!(directed(&mut planner, after(1)), [load(WAITING)]);
}

#[test]
fn work_that_can_run_on_another_device_alone_puts_no_idle_model_out_here() {
    let mut planner = beside_one_weighed_too_light(700);
    planner.supply(after(1), Supply::Unpriced { hosting: held(WAITING) });
    priced_at(&mut planner, WAITING, 700, card(1));
    planner.supply(after(1), Supply::Read { device: card(1), free: 300 });
    assert_eq!(directed(&mut planner, after(1)), []);
}
