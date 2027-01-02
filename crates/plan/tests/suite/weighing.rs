use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::backlog::Backlog;
use sift_plan::hosting::{DeviceId, DevicePlace, Hosting, ModelGroup, ModelId};
use sift_plan::lodgings::Supply;
use sift_plan::planner::{Happening, Planner, Reason};
use sift_plan::prices::{Price, Prices};
use sift_plan::reckoning::Directive;

pub(crate) const TOTAL: u64 = 1_000;
pub(crate) const TOLD: u64 = 100;
pub(crate) const LOAD: Duration = Duration::from_secs(2);
pub(crate) const PLACE: DeviceId = DeviceId { machine: 0, place: DevicePlace::Card(0) };

pub(crate) const fn held(model: u32) -> Hosting {
    Hosting { model: ModelId(model), device: PLACE }
}

pub(crate) fn after(seconds: u64) -> Moment {
    Moment::at(0).after(Duration::from_secs(seconds))
}

pub(crate) fn reads(planner: &mut Planner, free: u64, now: Moment) {
    planner.supply(now, Supply::Read { device: PLACE, free });
}

pub(crate) fn owes(planner: &mut Planner, model: u32, units: u64, now: Moment) {
    let backlog = Backlog { units, searches: 0, worth: 1.0, head: 1.0, since: now };
    planner.hear(now, Happening::Waits { model: ModelId(model), backlog });
}

pub(crate) fn directed(planner: &mut Planner, now: Moment) -> Vec<Directive> {
    planner.direct(now).into_iter().map(|one| one.directive).collect()
}

pub(crate) fn priced(told: &[u64]) -> Planner {
    offered_by(TOTAL, told)
}

pub(crate) fn offered_by(total: u64, told: &[u64]) -> Planner {
    let mut planner = Planner::default();
    planner.supply(after(0), Supply::Came { device: PLACE, total });
    reads(&mut planner, total, after(0));
    for (model, bytes) in (1..).zip(told) {
        let price = Price { size: 1, bytes: *bytes, each: 1e-3, built: true };
        let prices =
            Prices { group: ModelGroup(0), searched: false, sizes: vec![price], load: LOAD, build: Duration::ZERO };
        planner.supply(after(0), Supply::Priced { hosting: held(model), prices });
    }
    planner.hear(after(0), Happening::Works { busy: true });
    planner
}

pub(crate) fn landed(planner: &mut Planner, models: &[u32], now: Moment) {
    for model in models {
        owes(planner, *model, 1_000, now);
    }
    planner.direct(now);
    for model in models {
        planner.hear(now, Happening::Loaded { hosting: held(*model) });
    }
}

pub(crate) fn gone(planner: &mut Planner, model: u32, now: Moment) {
    planner.release(held(model), now);
    planner.hear(now, Happening::Unloaded { hosting: held(model) });
}

pub(crate) fn weights(planner: &Planner) -> Vec<u64> {
    let situation = planner.situation(after(0));
    situation.footings.values().flatten().map(|footing| footing.bytes).collect()
}

#[test]
fn a_model_that_landed_alone_counts_by_what_the_reading_after_it_shows_it_took() {
    let mut planner = priced(&[TOLD, TOLD]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, 400, after(2));
    assert_eq!(weights(&planner), [600, TOLD]);
    assert_eq!(planner.situation(after(2)).budgets.get(&PLACE), Some(&900));
}

#[test]
fn a_reading_that_shows_nothing_taken_leaves_the_price_as_it_was_told() {
    let mut planner = priced(&[TOLD]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, TOTAL, after(2));
    assert_eq!(weights(&planner), [TOLD]);
}

#[test]
fn models_that_landed_between_two_readings_share_what_was_taken_as_their_prices_stand_to_each_other() {
    let mut planner = priced(&[100, 200]);
    landed(&mut planner, &[1, 2], after(1));
    reads(&mut planner, 400, after(2));
    assert_eq!(weights(&planner), [200, 400]);
}

#[test]
fn a_model_that_landed_as_a_weighed_one_left_is_weighed_by_the_difference() {
    let mut planner = priced(&[100, 200]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, 700, after(2));
    landed(&mut planner, &[2], after(3));
    gone(&mut planner, 1, after(3));
    reads(&mut planner, 500, after(4));
    assert_eq!(weights(&planner), [300, 500]);
}

#[test]
fn a_model_that_gave_back_more_than_it_was_priced_at_counts_by_that_and_one_that_gave_less_keeps_its_price() {
    let weighed_by = |freed: u64| {
        let mut planner = priced(&[TOLD]);
        landed(&mut planner, &[1], after(1));
        reads(&mut planner, TOTAL - TOLD, after(2));
        gone(&mut planner, 1, after(3));
        reads(&mut planner, TOTAL - TOLD + freed, after(4));
        weights(&planner)
    };
    assert_eq!([weighed_by(60), weighed_by(TOLD)], [[TOLD], [TOLD]]);
    let mut planner = priced(&[TOLD]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, 100, after(2));
    gone(&mut planner, 1, after(3));
    reads(&mut planner, 400, after(4));
    assert_eq!(weights(&planner), [300]);
}

#[test]
fn a_weight_that_a_later_reading_cannot_hold_falls_back_and_never_below_what_was_told() {
    let mut planner = priced(&[TOLD]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, 50, after(2));
    assert_eq!(weights(&planner), [950]);
    reads(&mut planner, 700, after(3));
    assert_eq!(weights(&planner), [300]);
    reads(&mut planner, 100, after(4));
    assert_eq!(planner.situation(after(4)).budgets.get(&PLACE), Some(&300));
    reads(&mut planner, TOTAL, after(5));
    assert_eq!(weights(&planner), [TOLD]);
}

#[test]
fn memory_that_another_program_frees_as_a_model_leaves_is_not_weighed_onto_it() {
    let mut planner = priced(&[TOLD]);
    reads(&mut planner, 500, after(1));
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, 300, after(2));
    gone(&mut planner, 1, after(3));
    reads(&mut planner, 900, after(4));
    assert_eq!(weights(&planner), [200]);
}

#[test]
fn a_model_that_leaves_alone_is_weighed_by_what_it_gave_back_and_counts_so_as_another_leaves_when_it_lands() {
    for given_back in [200, 300] {
        let mut planner = priced(&[TOLD, TOLD]);
        landed(&mut planner, &[1, 2], after(1));
        reads(&mut planner, 400, after(2));
        gone(&mut planner, 1, after(3));
        reads(&mut planner, 400 + given_back, after(4));
        assert_eq!(weights(&planner), [given_back, 300]);
        landed(&mut planner, &[1], after(5));
        gone(&mut planner, 2, after(5));
        reads(&mut planner, 650, after(6));
        assert_eq!(weights(&planner), [given_back, 250]);
    }
}

#[test]
fn a_model_seen_to_take_less_than_it_was_told_to_keeps_that_weight_where_it_gives_back_still_less() {
    let mut planner = priced(&[TOLD]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, 940, after(2));
    gone(&mut planner, 1, after(3));
    reads(&mut planner, 970, after(4));
    assert_eq!(weights(&planner), [60]);
}

#[test]
fn a_model_that_leaves_as_one_of_unknown_weight_lands_keeps_its_weight() {
    let mut planner = priced(&[TOLD, TOLD, TOLD]);
    landed(&mut planner, &[1, 2], after(1));
    reads(&mut planner, 400, after(2));
    landed(&mut planner, &[3], after(3));
    gone(&mut planner, 1, after(3));
    reads(&mut planner, 500, after(4));
    assert_eq!(weights(&planner), [300, 300, TOLD]);
}

#[test]
fn models_that_left_between_two_readings_keep_the_weights_they_had() {
    for free in [TOTAL, 600] {
        let mut planner = priced(&[TOLD, TOLD]);
        reads(&mut planner, 800, after(1));
        landed(&mut planner, &[1, 2], after(1));
        reads(&mut planner, 500, after(2));
        gone(&mut planner, 1, after(3));
        gone(&mut planner, 2, after(3));
        reads(&mut planner, free, after(4));
        assert_eq!(weights(&planner), [150, 150]);
    }
}

fn reasons(planner: &mut Planner, now: Moment) -> Vec<Reason> {
    planner.direct(now).into_iter().map(|one| one.reason).collect()
}

#[test]
fn a_shortage_of_sifts_own_making_waits_for_the_first_call_of_a_model_that_landed_for_as_long_as_it_loaded() {
    let short = || {
        let mut planner = priced(&[TOLD]);
        landed(&mut planner, &[1], after(1));
        reads(&mut planner, 40, after(1));
        planner
    };
    let reason = [Reason::Short { bytes: 60 }];
    assert_eq!(reasons(&mut short(), after(1)), []);
    assert_eq!(reasons(&mut short(), after(4)), reason);
    let mut served = short();
    served.hear(after(1), Happening::Ran { hosting: held(1), units: 1, took: Some(Duration::from_millis(1)) });
    assert_eq!(reasons(&mut served, after(1)), reason);
}

#[test]
fn a_shortage_that_another_program_makes_puts_out_a_model_that_only_just_landed() {
    let mut planner = priced(&[TOLD]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, TOTAL - TOLD, after(1));
    reads(&mut planner, 40, after(1));
    assert_eq!(reasons(&mut planner, after(1)), [Reason::Short { bytes: 60 }]);
}

fn sought_and_landed(planner: &mut Planner, model: u32, now: Moment) {
    planner.hear(now, Happening::Sought { model: ModelId(model), stay: Duration::from_mins(5) });
    planner.direct(now);
    planner.hear(now, Happening::Loaded { hosting: held(model) });
}

fn ran(planner: &mut Planner, model: u32, units: u64, now: Moment) {
    planner.hear(now, Happening::Ran { hosting: held(model), units, took: Some(Duration::from_millis(units)) });
}

#[test]
fn in_a_shortage_a_model_kept_by_its_stay_leaves_before_one_whose_search_is_under_way() {
    let mut planner = priced(&[TOLD, TOLD]);
    sought_and_landed(&mut planner, 1, after(1));
    sought_and_landed(&mut planner, 2, after(1));
    ran(&mut planner, 2, 1, after(2));
    reads(&mut planner, TOTAL - 2 * TOLD, after(2));
    reads(&mut planner, 40, after(3));
    assert_eq!(directed(&mut planner, after(3)), [Directive::Unload { hosting: held(2) }]);
}

#[test]
fn a_model_kept_by_its_stay_that_is_loaded_for_work_is_said_to_be_loaded_for_work() {
    let mut planner = priced(&[TOLD]);
    sought_and_landed(&mut planner, 1, after(1));
    ran(&mut planner, 1, 1, after(2));
    gone(&mut planner, 1, after(3));
    assert_eq!(reasons(&mut planner, after(3)), []);
    owes(&mut planner, 1, 1_000, after(4));
    assert_eq!(reasons(&mut planner, after(4)), [Reason::Work]);
}

#[test]
fn the_most_units_that_one_call_of_a_model_carried_are_kept() {
    let mut planner = priced(&[TOLD]);
    landed(&mut planner, &[1], after(1));
    for units in [3, 200, 1] {
        ran(&mut planner, 1, units, after(2));
    }
    assert_eq!(planner.situation(after(2)).calls.get(&ModelId(1)), Some(&200));
}

#[test]
fn a_hosting_said_to_be_out_twice_gives_its_memory_back_once() {
    let mut planner = priced(&[TOLD, TOLD]);
    landed(&mut planner, &[1, 2], after(1));
    reads(&mut planner, TOTAL - 2 * TOLD, after(2));
    gone(&mut planner, 1, after(3));
    planner.hear(after(3), Happening::Unloaded { hosting: held(1) });
    reads(&mut planner, 500, after(4));
    assert_eq!(planner.situation(after(4)).budgets.get(&PLACE), Some(&(500 + TOLD - TOTAL / 10)));
}

#[test]
fn what_a_forgotten_hosting_gave_back_is_counted_for_no_other() {
    let mut planner = priced(&[TOLD, TOLD]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, 700, after(2));
    gone(&mut planner, 1, after(3));
    planner.supply(after(3), Supply::Unpriced { hosting: held(1) });
    reads(&mut planner, TOTAL, after(4));
    assert_eq!(weights(&planner), [TOLD]);
    assert_eq!(planner.situation(after(4)).budgets.get(&PLACE), Some(&900));
}

#[test]
fn a_weight_falls_back_also_where_a_model_that_is_out_is_listed_before_it() {
    let mut planner = priced(&[TOLD, TOLD]);
    landed(&mut planner, &[2], after(1));
    reads(&mut planner, 50, after(2));
    assert_eq!(weights(&planner), [TOLD, 950]);
    reads(&mut planner, 700, after(3));
    assert_eq!(weights(&planner), [TOLD, 300]);
}
