use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::hosting::{DeviceId, Hosting, ModelGroup, ModelId};
use sift_plan::lodgings::Supply;
use sift_plan::planner::{Happening, Planner};
use sift_plan::prices::{Price, Prices};
use sift_plan::reckoning::Directive;

use crate::weighing::{
    LOAD, PLACE, TOLD, TOTAL, after, directed, held, landed, offered_by, owes, priced, reads, weights,
};
use crate::world::UNREAD;

pub(crate) const SMALL: u64 = 50;
pub(crate) const LOAD_FIRST: Directive = Directive::Load { hosting: held(1), size: 1 };
pub(crate) const LOAD_SECOND: Directive = Directive::Load { hosting: held(2), size: 1 };

pub(crate) fn refused_beside_a_small_one() -> Planner {
    let mut planner = priced(&[SMALL, 300]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, TOTAL - SMALL, after(2));
    owes(&mut planner, 2, 10_000, after(2));
    assert_eq!(directed(&mut planner, after(2)), [LOAD_SECOND]);
    planner.hear(after(3), Happening::Unloaded { hosting: held(2) });
    planner.supply(after(3), Supply::Crowded { hosting: held(2), size: 1 });
    assert_eq!(directed(&mut planner, after(3)), []);
    owes(&mut planner, 1, 0, after(3));
    planner
}

pub(crate) fn offered(planner: &Planner, now: Moment) -> Option<u64> {
    planner.situation(now).budgets.get(&PLACE).copied()
}

fn asked_alone(planner: &mut Planner, free: u64, now: Moment) {
    assert_eq!(directed(planner, now), [Directive::Unload { hosting: held(1) }]);
    assert_eq!(directed(planner, now), []);
    planner.hear(now, Happening::Unloaded { hosting: held(1) });
    reads(planner, free, now);
    assert_eq!(directed(planner, now), [LOAD_SECOND]);
}

#[test]
fn a_model_whose_load_failed_beside_another_is_asked_for_again_only_with_more_memory_than_was_free() {
    let mut planner = priced(&[300, 300]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, 700, after(2));
    owes(&mut planner, 2, 1_000, after(2));
    let load = Directive::Load { hosting: held(2), size: 1 };
    assert_eq!(directed(&mut planner, after(2)), [load]);
    planner.hear(after(3), Happening::Unloaded { hosting: held(2) });
    planner.supply(after(3), Supply::Crowded { hosting: held(2), size: 1 });
    assert_eq!(directed(&mut planner, after(3)), []);
    reads(&mut planner, 700, after(4));
    assert_eq!((weights(&planner), directed(&mut planner, after(4))), (vec![300, 701], vec![]));
    owes(&mut planner, 1, 0, after(5));
    assert_eq!(directed(&mut planner, after(5)), [Directive::Unload { hosting: held(1) }]);
    planner.hear(after(5), Happening::Unloaded { hosting: held(1) });
    reads(&mut planner, TOTAL, after(6));
    assert_eq!(directed(&mut planner, after(6)), [load]);
}

#[test]
fn a_model_whose_load_failed_beside_one_smaller_than_the_tenth_is_asked_for_alone_and_weighed_when_it_lands() {
    let mut planner = refused_beside_a_small_one();
    reads(&mut planner, TOTAL - SMALL, after(4));
    asked_alone(&mut planner, TOTAL, after(5));
    planner.hear(after(6), Happening::Loaded { hosting: held(2) });
    reads(&mut planner, 600, after(6));
    assert_eq!(weights(&planner), [SMALL, 400]);
    owes(&mut planner, 1, 1_000, after(6));
    assert_eq!(directed(&mut planner, after(6)), [Directive::Load { hosting: held(1), size: 1 }]);
}

#[test]
fn a_refused_model_is_asked_for_alone_only_while_that_leaves_no_less_memory_free_than_there_was() {
    let mut planner = refused_beside_a_small_one();
    reads(&mut planner, TOTAL - SMALL, after(4));
    reads(&mut planner, TOTAL - 2 * SMALL - 1, after(5));
    assert_eq!((directed(&mut planner, after(5)), weights(&planner)), (vec![], vec![SMALL, 951]));
    reads(&mut planner, TOTAL - 2 * SMALL, after(6));
    asked_alone(&mut planner, TOTAL - SMALL, after(6));
    assert_eq!(weights(&planner), [SMALL, 850]);
}

#[test]
fn a_refused_model_weighs_no_more_than_the_least_that_the_device_offered_while_work_goes_on() {
    let mut planner = refused_beside_a_small_one();
    owes(&mut planner, 1, 100_000, after(3));
    reads(&mut planner, 700, after(4));
    planner.direct(after(4));
    reads(&mut planner, 720, after(5));
    planner.direct(after(5));
    assert_eq!((offered(&planner, after(5)), weights(&planner)), (Some(650), vec![SMALL, 650]));
}

#[test]
fn a_refused_model_never_weighs_less_than_it_was_told_to() {
    let mut planner = refused_beside_a_small_one();
    reads(&mut planner, 200, after(4));
    assert_eq!(weights(&planner), [SMALL, 300]);
    assert_eq!(directed(&mut planner, after(4)), []);
    assert_eq!((offered(&planner, after(4)), weights(&planner)), (Some(150), vec![SMALL, 300]));
}

#[test]
fn a_refused_model_that_landed_alone_keeps_the_weight_it_was_granted_while_it_is_in() {
    let mut planner = refused_beside_a_small_one();
    reads(&mut planner, TOTAL - SMALL, after(4));
    asked_alone(&mut planner, TOTAL, after(5));
    planner.hear(after(6), Happening::Loaded { hosting: held(2) });
    for free in [100, 50] {
        reads(&mut planner, free, after(6));
        planner.direct(after(6));
        assert_eq!(weights(&planner), [SMALL, 900]);
    }
    assert_eq!(offered(&planner, after(6)), Some(850));
}

#[test]
fn what_a_device_offers_a_refused_model_is_reckoned_anew_only_while_no_model_loads_or_leaves_there() {
    let mut planner = refused_beside_a_small_one();
    reads(&mut planner, TOTAL - SMALL, after(4));
    asked_alone(&mut planner, TOTAL, after(5));
    planner.hear(after(6), Happening::Unloaded { hosting: held(2) });
    owes(&mut planner, 2, 0, after(6));
    owes(&mut planner, 1, 1_000, after(6));
    assert_eq!(directed(&mut planner, after(6)), [Directive::Load { hosting: held(1), size: 1 }]);
    reads(&mut planner, 900, after(7));
    planner.direct(after(7));
    assert_eq!(weights(&planner), [SMALL, 900]);
    planner.hear(after(8), Happening::Loaded { hosting: held(1) });
    reads(&mut planner, 930, after(8));
    planner.direct(after(8));
    assert_eq!(weights(&planner), [70, 900]);
    reads(&mut planner, 920, after(9));
    planner.direct(after(9));
    assert_eq!(weights(&planner), [70, 890]);
    planner.release(held(1), after(10));
    reads(&mut planner, 800, after(10));
    planner.direct(after(10));
    assert_eq!(weights(&planner), [70, 890]);
}

#[test]
fn a_refused_model_is_asked_for_alone_also_while_a_model_loads_on_another_device() {
    let mut planner = refused_beside_a_small_one();
    let elsewhere = Hosting { model: ModelId(3), device: DeviceId { machine: 1, ..PLACE } };
    planner.supply(after(3), Supply::Came { device: elsewhere.device, total: TOTAL });
    planner.supply(after(3), Supply::Read { device: elsewhere.device, free: TOTAL });
    let price = Price { size: 1, bytes: TOLD, each: 1e-3, built: true };
    let prices =
        Prices { group: ModelGroup(0), searched: false, sizes: vec![price], load: LOAD, build: Duration::ZERO };
    planner.supply(after(3), Supply::Priced { hosting: elsewhere, prices });
    owes(&mut planner, 3, 1_000, after(3));
    assert_eq!(directed(&mut planner, after(3)), [Directive::Load { hosting: elsewhere, size: 1 }]);
    reads(&mut planner, TOTAL - SMALL, after(4));
    asked_alone(&mut planner, TOTAL, after(5));
}

#[test]
fn a_load_that_failed_at_a_size_that_is_not_told_leaves_the_weights_as_they_are() {
    let mut planner = priced(&[TOLD]);
    planner.supply(after(1), Supply::Crowded { hosting: held(1), size: 9 });
    assert_eq!(weights(&planner), [TOLD]);
}

pub(crate) fn crowded(planner: &mut Planner, model: u32, now: Moment) {
    planner.hear(now, Happening::Unloaded { hosting: held(model) });
    planner.supply(now, Supply::Crowded { hosting: held(model), size: 1 });
}

pub(crate) fn refused_where_no_memory_is_read() -> Planner {
    let mut planner = offered_by(UNREAD, &[SMALL, 300]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, UNREAD, after(2));
    owes(&mut planner, 2, 10_000, after(2));
    assert_eq!(directed(&mut planner, after(2)), [LOAD_SECOND]);
    crowded(&mut planner, 2, after(3));
    assert_eq!(directed(&mut planner, after(3)), []);
    owes(&mut planner, 1, 0, after(3));
    reads(&mut planner, UNREAD, after(4));
    planner
}

#[test]
fn a_model_refused_on_a_device_whose_memory_is_not_read_is_asked_for_alone_once_the_other_has_left() {
    let mut planner = refused_where_no_memory_is_read();
    assert_eq!(directed(&mut planner, after(4)), [Directive::Unload { hosting: held(1) }]);
    reads(&mut planner, UNREAD, after(5));
    assert_eq!(directed(&mut planner, after(5)), []);
    planner.hear(after(5), Happening::Unloaded { hosting: held(1) });
    assert_eq!(directed(&mut planner, after(5)), [LOAD_SECOND]);
    owes(&mut planner, 1, 1_000, after(6));
    assert_eq!(directed(&mut planner, after(6)), []);
}

#[test]
fn a_model_struck_alone_on_a_device_whose_memory_is_not_read_leaves_the_device_to_the_others() {
    let mut planner = refused_where_no_memory_is_read();
    planner.direct(after(4));
    planner.hear(after(5), Happening::Unloaded { hosting: held(1) });
    assert_eq!(directed(&mut planner, after(5)), [LOAD_SECOND]);
    planner.hear(after(6), Happening::Unloaded { hosting: held(2) });
    planner.supply(after(6), Supply::Unpriced { hosting: held(2) });
    owes(&mut planner, 1, 1_000, after(6));
    assert_eq!(directed(&mut planner, after(6)), [LOAD_FIRST]);
}

fn both_refused_at_once(free: u64) -> Planner {
    let mut planner = priced(&[200, 300]);
    reads(&mut planner, free, after(1));
    owes(&mut planner, 1, 1_000, after(1));
    owes(&mut planner, 2, 1_000, after(1));
    assert_eq!(directed(&mut planner, after(1)), [LOAD_FIRST, LOAD_SECOND]);
    crowded(&mut planner, 1, after(2));
    crowded(&mut planner, 2, after(2));
    planner
}

#[test]
fn models_whose_loads_failed_beside_each_other_are_each_asked_for_alone_though_no_more_memory_is_free() {
    let mut planner = both_refused_at_once(990);
    reads(&mut planner, 990, after(3));
    reads(&mut planner, 980, after(4));
    assert_eq!(directed(&mut planner, after(4)), [LOAD_FIRST]);
    assert_eq!(weights(&planner), [880, 880]);
    planner.hear(after(5), Happening::Unloaded { hosting: held(1) });
    planner.supply(after(5), Supply::Unpriced { hosting: held(1) });
    assert_eq!(directed(&mut planner, after(5)), [LOAD_SECOND]);
}

#[test]
fn a_model_refused_beside_another_load_had_what_was_free_less_what_the_other_was_told_to_take() {
    let mut planner = both_refused_at_once(990);
    reads(&mut planner, 990, after(3));
    let tried_at = |held_planner: &Planner, free: u64| {
        let mut tried = held_planner.clone();
        reads(&mut tried, free, after(4));
        tried.direct(after(4));
        weights(&tried)
    };
    assert_eq!(tried_at(&planner, 790), [690, 690]);
    assert_eq!(tried_at(&planner, 789), [689, 991]);
    assert_eq!(tried_at(&planner, 690), [590, 991]);
    assert_eq!(tried_at(&planner, 689), [991, 991]);
}

#[test]
fn what_a_refused_model_had_counts_the_larger_of_two_sizes_of_the_other_and_no_model_of_another_device() {
    let mut planner = both_refused_at_once(990);
    let elsewhere = Hosting { model: ModelId(3), device: DeviceId { machine: 1, ..PLACE } };
    planner.supply(after(2), Supply::Came { device: elsewhere.device, total: TOTAL });
    let sized = |size: u32, bytes: u64| Price { size, bytes, each: 1e-3, built: true };
    let told =
        |sizes: Vec<Price>| Prices { group: ModelGroup(0), searched: false, sizes, load: LOAD, build: Duration::ZERO };
    planner.supply(after(2), Supply::Priced { hosting: held(2), prices: told(vec![sized(1, 300), sized(2, 400)]) });
    planner.supply(after(2), Supply::Crowded { hosting: held(2), size: 2 });
    planner.supply(after(2), Supply::Priced { hosting: elsewhere, prices: told(vec![sized(1, 100)]) });
    planner.supply(after(2), Supply::Crowded { hosting: elsewhere, size: 1 });
    reads(&mut planner, 990, after(3));
    let first_at = |free: u64| {
        let mut tried = planner.clone();
        reads(&mut tried, free, after(4));
        tried.direct(after(4));
        weights(&tried).first().copied()
    };
    assert_eq!((first_at(590), first_at(589)), (Some(490), Some(991)));
}

#[test]
fn a_load_waits_until_what_leaves_and_what_loads_leave_it_room_though_no_reading_shows_them() {
    let mut planner = priced(&[400, 300, 300]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, TOTAL, after(2));
    owes(&mut planner, 1, 0, after(2));
    owes(&mut planner, 2, 1_000, after(2));
    assert_eq!(directed(&mut planner, after(2)), [LOAD_SECOND]);
    planner.release(held(1), after(3));
    owes(&mut planner, 3, 1_000, after(3));
    assert_eq!(directed(&mut planner, after(3)), []);
    planner.hear(after(4), Happening::Unloaded { hosting: held(1) });
    assert_eq!(directed(&mut planner, after(4)), [Directive::Load { hosting: held(3), size: 1 }]);
}
