use std::time::Duration;

use sift_plan::hosting::ModelGroup;
use sift_plan::ledger::FormRoom;
use sift_plan::lodgings::Supply;
use sift_plan::planner::{Happening, Planner};
use sift_plan::prices::{Price, Prices};
use sift_plan::reckoning::Directive;

use crate::marks::{barred, noted, priced_at, room, stay_again};
use crate::refusals::LOAD_FIRST;
use crate::weighing::{LOAD, PLACE, TOTAL, after, directed, gone, held, landed, owes, priced, reads, weights};

const LARGE: u64 = 800;
const LITTLE: u64 = 400;

#[test]
fn a_note_is_forgotten_by_a_later_stay_that_a_reading_saw_fit_though_that_stay_ended_by_a_loss() {
    let mut planner = noted(TOTAL);
    assert_eq!(directed(&mut planner, after(10)), [LOAD_FIRST]);
    planner.hear(after(10), Happening::Loaded { hosting: held(1) });
    reads(&mut planner, 700, after(11));
    planner.hear(after(1_000), Happening::Unloaded { hosting: held(1) });
    reads(&mut planner, TOTAL, after(1_001));
    assert_eq!(directed(&mut planner, after(1_001)), [LOAD_FIRST]);
    planner.hear(after(1_002), Happening::Loaded { hosting: held(1) });
    reads(&mut planner, 50, after(1_003));
    gone(&mut planner, 1, after(1_004));
    reads(&mut planner, TOTAL, after(1_005));
    assert_eq!(room(&planner, 1_005), FormRoom::Enough);
}

#[test]
fn what_a_model_of_sift_holds_counts_as_free_for_a_noted_one_at_the_weight_that_was_measured() {
    let mut planner = priced(&[300, 100]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, 50, after(2));
    planner.direct(after(9));
    planner.hear(after(9), Happening::Unloaded { hosting: held(1) });
    reads(&mut planner, TOTAL, after(10));
    owes(&mut planner, 1, 0, after(10));
    landed(&mut planner, &[2], after(11));
    reads(&mut planner, 850, after(12));
    assert_eq!((room(&planner, 12), weights(&planner).get(1)), (FormRoom::Enough, Some(&150)));
}

fn in_two_sizes() -> Planner {
    let mut planner = Planner::default();
    planner.supply(after(0), Supply::Came { device: PLACE, total: TOTAL });
    reads(&mut planner, TOTAL, after(0));
    let price = |size, bytes, each| Price { size, bytes, each, built: true };
    let sizes = vec![price(1, LITTLE, 1e-2), price(2, LARGE, 1e-3)];
    let prices = Prices { group: ModelGroup(0), searched: false, sizes, load: LOAD, build: Duration::ZERO };
    planner.supply(after(0), Supply::Priced { hosting: held(1), prices });
    planner.hear(after(0), Happening::Works { busy: true });
    owes(&mut planner, 1, 1_000_000, after(1));
    planner
}

#[test]
fn a_large_form_that_was_noted_is_open_again_once_its_room_is_back_though_the_small_one_lies_loaded_meanwhile() {
    let mut planner = in_two_sizes();
    let load = |size| Directive::Load { hosting: held(1), size };
    assert_eq!(directed(&mut planner, after(1)), [load(2)]);
    planner.hear(after(2), Happening::Loaded { hosting: held(1) });
    reads(&mut planner, 90, after(3));
    gone(&mut planner, 1, after(9));
    reads(&mut planner, 700, after(10));
    assert_eq!(directed(&mut planner, after(10)), [load(1)]);
    planner.hear(after(11), Happening::Loaded { hosting: held(1) });
    reads(&mut planner, 300, after(12));
    reads(&mut planner, 600, after(13));
    planner.direct(after(100_000));
    assert_eq!(weights(&planner), [LITTLE, 900]);
}

#[test]
fn a_noted_form_keeps_its_weight_while_it_lies_loaded_again_whatever_other_programs_take() {
    let mut planner = noted(700);
    reads(&mut planner, 800, after(11));
    assert_eq!(directed(&mut planner, after(11)), [LOAD_FIRST]);
    planner.hear(after(12), Happening::Loaded { hosting: held(1) });
    reads(&mut planner, 500, after(13));
    reads(&mut planner, 200, after(14));
    assert_eq!(weights(&planner), [300]);
}

fn confirmed_by_a_spike(planner: &mut Planner, second: u64) -> FormRoom {
    let at = |later: u64| after(second.saturating_add(later));
    assert_eq!(directed(planner, at(0)), [LOAD_FIRST]);
    planner.hear(at(0), Happening::Loaded { hosting: held(1) });
    reads(planner, 50, at(1));
    gone(planner, 1, at(2));
    reads(planner, TOTAL, at(3));
    room(planner, second.saturating_add(3))
}

#[test]
fn a_model_lost_long_after_a_shortage_that_passed_was_not_lost_to_it() {
    let mut planner = priced(&[300]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, 50, after(2));
    reads(&mut planner, 700, after(3));
    planner.hear(after(1_000), Happening::Unloaded { hosting: held(1) });
    reads(&mut planner, TOTAL, after(1_001));
    assert_eq!(confirmed_by_a_spike(&mut planner, 1_001), FormRoom::Enough);
}

#[test]
fn a_shortage_of_an_earlier_stay_is_not_what_a_later_one_lost_its_call_to() {
    let mut planner = noted(TOTAL);
    assert_eq!(directed(&mut planner, after(10)), [LOAD_FIRST]);
    planner.hear(after(10), Happening::Loaded { hosting: held(1) });
    reads(&mut planner, 700, after(11));
    planner.supply(after(12), Supply::Strained { hosting: held(1) });
    planner.hear(after(12), Happening::Unloaded { hosting: held(1) });
    reads(&mut planner, TOTAL, after(13));
    assert_eq!(confirmed_by_a_spike(&mut planner, 13), FormRoom::Enough);
}

#[test]
fn a_form_that_a_reading_showed_fitting_is_noted_again_and_not_confirmed_by_a_second_spike() {
    let mut planner = noted(TOTAL);
    assert_eq!(directed(&mut planner, after(10)), [LOAD_FIRST]);
    planner.hear(after(10), Happening::Loaded { hosting: held(1) });
    reads(&mut planner, 700, after(11));
    reads(&mut planner, 50, after(10_000));
    gone(&mut planner, 1, after(10_001));
    reads(&mut planner, TOTAL, after(10_002));
    assert_eq!(room(&planner, 10_002), FormRoom::Enough);
}

#[test]
fn a_call_lost_while_the_device_was_short_and_another_model_was_leaving_was_lost_to_the_shortage() {
    let mut planner = priced(&[300, 300]);
    landed(&mut planner, &[1, 2], after(1));
    reads(&mut planner, 400, after(2));
    planner.release(held(2), after(3));
    reads(&mut planner, 50, after(4));
    planner.hear(after(5), Happening::Unloaded { hosting: held(2) });
    reads(&mut planner, 700, after(6));
    planner.supply(after(7), Supply::Strained { hosting: held(1) });
    planner.hear(after(7), Happening::Unloaded { hosting: held(1) });
    reads(&mut planner, 940, after(8));
    planner.direct(after(10_000));
    assert_eq!((room(&planner, 10_000), weights(&planner).first()), (FormRoom::Enough, Some(&840)));
}

#[test]
fn a_model_named_anew_while_it_loads_is_not_noted_for_that_stay() {
    let ended_by = |end: fn(&mut Planner)| {
        let mut planner = priced(&[300]);
        owes(&mut planner, 1, 1_000, after(1));
        assert_eq!(directed(&mut planner, after(1)), [LOAD_FIRST]);
        planner.supply(after(2), Supply::Anew { hosting: held(1) });
        planner.hear(after(3), Happening::Loaded { hosting: held(1) });
        reads(&mut planner, 50, after(4));
        end(&mut planner);
        reads(&mut planner, 900, after(6));
        room(&planner, 6)
    };
    assert_eq!(ended_by(|planner| gone(planner, 1, after(5))), FormRoom::Enough);
    let lost = |planner: &mut Planner| planner.hear(after(5), Happening::Unloaded { hosting: held(1) });
    assert_eq!(ended_by(lost), FormRoom::Enough);
}

#[test]
fn what_was_free_before_a_load_is_not_taken_from_a_reading_of_a_device_that_has_moved_since() {
    let mut planner = priced(&[300, 300]);
    owes(&mut planner, 2, 1_000, after(1));
    planner.direct(after(1));
    planner.hear(after(2), Happening::Loaded { hosting: held(2) });
    owes(&mut planner, 1, 1_000, after(3));
    assert_eq!(directed(&mut planner, after(3)), [LOAD_FIRST]);
    planner.hear(after(4), Happening::Loaded { hosting: held(1) });
    gone(&mut planner, 2, after(5));
    for second in [6, 7] {
        reads(&mut planner, 60, after(second));
    }
    gone(&mut planner, 1, after(8));
    reads(&mut planner, 950, after(9));
    assert_eq!(room(&planner, 9), FormRoom::Enough);
}

#[test]
fn a_stay_that_a_reading_showed_fitting_counts_for_no_confirmation_though_the_next_one_never_fits() {
    let after_a_first_stay = |first: &[u64]| {
        let mut planner = priced(&[300]);
        reads(&mut planner, TOTAL, after(0));
        landed(&mut planner, &[1], after(1));
        for free in first {
            reads(&mut planner, *free, after(2));
        }
        gone(&mut planner, 1, after(3));
        reads(&mut planner, TOTAL, after(1_000));
        confirmed_by_a_spike(&mut planner, 1_000)
    };
    assert_eq!((after_a_first_stay(&[700, 50]), after_a_first_stay(&[50])), (FormRoom::Enough, FormRoom::Never));
}

#[test]
fn a_reading_taken_after_a_call_was_lost_and_before_that_is_known_does_not_show_the_form_fitting() {
    let mut planner = noted(TOTAL);
    assert_eq!(directed(&mut planner, after(10)), [LOAD_FIRST]);
    planner.hear(after(10), Happening::Loaded { hosting: held(1) });
    for free in [50, TOTAL] {
        reads(&mut planner, free, after(11));
    }
    planner.supply(after(12), Supply::Strained { hosting: held(1) });
    planner.hear(after(12), Happening::Unloaded { hosting: held(1) });
    reads(&mut planner, TOTAL, after(13));
    assert_eq!(room(&planner, 13), FormRoom::Never);
}

#[test]
fn a_confirmed_form_that_is_short_again_in_the_whole_device_never_fits_at_once() {
    let mut planner = noted(700);
    reads(&mut planner, 800, after(11));
    stay_again(&mut planner, 99, 11);
    reads(&mut planner, 700, after(14));
    assert_eq!(room(&planner, 14), barred(801, 700));
    reads(&mut planner, TOTAL, after(1_000));
    stay_again(&mut planner, 99, 1_000);
    assert_eq!(room(&planner, 1_003), FormRoom::Never);
}

#[test]
fn what_was_read_while_a_form_was_asked_for_alone_is_counted_anew_once_a_reading_shows_it_fitting() {
    let mut planner = priced(&[300, 300]);
    landed(&mut planner, &[1, 2], after(1));
    reads(&mut planner, 50, after(2));
    for model in [1, 2] {
        gone(&mut planner, model, after(3));
    }
    reads(&mut planner, 600, after(1_000));
    owes(&mut planner, 1, 0, after(1_000));
    owes(&mut planner, 2, 1_000, after(1_000));
    let load = Directive::Load { hosting: held(2), size: 1 };
    assert_eq!(directed(&mut planner, after(1_000)), [load]);
    planner.supply(after(1_001), Supply::Unread { device: PLACE });
    planner.hear(after(1_002), Happening::Loaded { hosting: held(2) });
    reads(&mut planner, 50, after(1_003));
    reads(&mut planner, 300, after(1_004));
    let half_of_both = 950 / 2;
    assert_eq!(planner.situation(after(1_004)).budgets.get(&PLACE), Some(&(300 + half_of_both - 100)));
}

#[test]
fn a_model_that_is_told_as_unloaded_after_its_device_went_is_loaded_once_the_device_comes_again() {
    let mut planner = priced(&[300]);
    landed(&mut planner, &[1], after(1));
    planner.supply(after(2), Supply::Went { device: PLACE });
    planner.hear(after(3), Happening::Unloaded { hosting: held(1) });
    planner.supply(after(4), Supply::Came { device: PLACE, total: TOTAL });
    reads(&mut planner, TOTAL, after(4));
    planner.supply(after(4), Supply::Priced { hosting: held(1), prices: priced_at(300) });
    owes(&mut planner, 1, 1_000, after(4));
    assert_eq!(directed(&mut planner, after(4)), [LOAD_FIRST]);
}
