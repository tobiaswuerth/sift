use std::time::Duration;

use sift_plan::hosting::ModelGroup;
use sift_plan::ledger::{FormRoom, RoomLacking};
use sift_plan::lodgings::Supply;
use sift_plan::planner::{FormAt, Happening, Planner, form_room};
use sift_plan::prices::{Price, Prices};
use sift_plan::reckoning::Directive;
use sift_testkit::seeded::Seeded;

use crate::refusals::{LOAD_FIRST, SMALL, offered};
use crate::weighing::{
    LOAD, PLACE, TOTAL, after, directed, gone, held, landed, offered_by, owes, priced, reads, weights,
};

pub(crate) fn room(planner: &Planner, second: u64) -> FormRoom {
    form_room(planner, FormAt { hosting: held(1), size: 1 }, after(second))
}

pub(crate) const fn barred(needs: u64, free: u64) -> FormRoom {
    FormRoom::Barred(RoomLacking { needs, free })
}

fn left_together(told: &[u64; 2], shares: [u64; 2]) -> Planner {
    let mut planner = priced(told);
    landed(&mut planner, &[1, 2], after(1));
    reads(&mut planner, 0, after(2));
    assert_eq!(weights(&planner), shares);
    for model in [1, 2] {
        planner.release(held(model), after(3));
        planner.hear(after(3), Happening::Unloaded { hosting: held(model) });
    }
    owes(&mut planner, 2, 0, after(3));
    planner
}

#[test]
fn models_put_out_together_as_short_are_asked_for_with_the_device_to_themselves_where_it_cannot_give_their_shares() {
    let asked = |told: [u64; 2], shares: [u64; 2], free: u64| {
        let mut planner = left_together(&told, shares);
        reads(&mut planner, free, after(4));
        (directed(&mut planner, after(4)), weights(&planner).first().copied())
    };
    assert_eq!(asked([340, 60], [850, 150], 875), (vec![LOAD_FIRST], Some(775)));
    assert_eq!(asked([800, SMALL], [941, 59], TOTAL), (vec![LOAD_FIRST], Some(900)));
    assert_eq!(asked([810, 90], [900, 100], TOTAL), (vec![LOAD_FIRST], Some(900)));
    assert_eq!(asked([810, 90], [900, 100], TOTAL - SMALL), (vec![LOAD_FIRST], Some(850)));
}

#[test]
fn a_model_asked_for_alone_weighs_what_the_device_can_give_until_naming_it_anew_brings_the_price() {
    let mut planner = left_together(&[340, 60], [850, 150]);
    owes(&mut planner, 1, 0, after(4));
    let mut first_at = |free: u64, at: u64| {
        reads(&mut planner, free, after(at));
        planner.direct(after(at));
        weights(&planner).first().copied()
    };
    assert_eq!([first_at(875, 4), first_at(TOTAL, 100_000)], [Some(775), Some(900)]);
    let mut anew = left_together(&[340, 60], [850, 150]);
    owes(&mut anew, 1, 0, after(4));
    anew.supply(after(4), Supply::Anew { hosting: held(1) });
    reads(&mut anew, 875, after(4));
    anew.direct(after(4));
    assert_eq!(weights(&anew).first(), Some(&340));
}

#[test]
fn a_weight_beyond_what_the_device_can_give_now_is_not_believed_and_the_price_holds_again() {
    let asked = |free: u64| {
        let mut planner = priced(&[500]);
        landed(&mut planner, &[1], after(1));
        reads(&mut planner, 200, after(2));
        gone(&mut planner, 1, after(3));
        reads(&mut planner, TOTAL, after(4));
        reads(&mut planner, free, after(5));
        (directed(&mut planner, after(5)), weights(&planner))
    };
    assert_eq!(asked(900), (vec![LOAD_FIRST], vec![800]));
    assert_eq!(asked(899), (vec![LOAD_FIRST], vec![500]));
}

#[test]
fn a_reading_sampled_before_the_last_move_on_its_device_teaches_nothing() {
    let mut planner = priced(&[300]);
    landed(&mut planner, &[1], after(3));
    reads(&mut planner, TOTAL, after(2));
    reads(&mut planner, 400, after(4));
    assert_eq!(weights(&planner), [600]);
    gone(&mut planner, 1, after(6));
    reads(&mut planner, 700, after(5));
    reads(&mut planner, TOTAL, after(7));
    assert_eq!((weights(&planner), offered(&planner, after(7))), (vec![600], Some(900)));
}

pub(crate) fn noted(free: u64) -> Planner {
    let mut planner = priced(&[300]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, 50, after(2));
    assert_eq!(directed(&mut planner, after(9)), [Directive::Unload { hosting: held(1) }]);
    planner.hear(after(9), Happening::Unloaded { hosting: held(1) });
    assert_eq!((room(&planner, 9), weights(&planner)), (FormRoom::Enough, vec![u64::MAX]));
    reads(&mut planner, free, after(10));
    planner
}

#[test]
fn a_form_put_out_as_short_when_alone_is_asked_for_again_once_what_was_missing_is_free_beside_what_the_device_had() {
    let mut planner = noted(700);
    for (free, found, asked) in [(749, barred(750, 749), vec![]), (750, FormRoom::Enough, vec![LOAD_FIRST])] {
        let mut later = planner.clone();
        reads(&mut later, free, after(11));
        assert_eq!((room(&later, 11), directed(&mut later, after(11))), (found, asked));
    }
    reads(&mut planner, TOTAL, after(12));
    reads(&mut planner, 650, after(13));
    assert_eq!(room(&planner, 13), barred(750, 650));
    planner.supply(after(14), Supply::Anew { hosting: held(1) });
    assert_eq!((room(&planner, 14), weights(&planner)), (FormRoom::Enough, vec![950]));
}

#[test]
fn a_form_that_was_noted_once_never_needs_more_than_the_room_it_was_loaded_with() {
    assert_eq!(room(&noted(TOTAL), 10), FormRoom::Enough);
    let mut planner = priced(&[300]);
    reads(&mut planner, 700, after(0));
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, 50, after(2));
    gone(&mut planner, 1, after(3));
    reads(&mut planner, 699, after(4));
    assert_eq!(room(&planner, 4), barred(700, 699));
    reads(&mut planner, 700, after(5));
    assert_eq!(room(&planner, 5), FormRoom::Enough);
}

pub(crate) fn stay_again(planner: &mut Planner, free: u64, second: u64) {
    assert_eq!(directed(planner, after(second)), [LOAD_FIRST]);
    planner.hear(after(second), Happening::Loaded { hosting: held(1) });
    reads(planner, free, after(second.saturating_add(1)));
    gone(planner, 1, after(second.saturating_add(2)));
}

#[test]
fn a_second_stay_in_a_row_that_was_short_needs_what_was_missing_beside_the_room_it_was_loaded_with() {
    let second = |free: u64| {
        let mut planner = noted(700);
        reads(&mut planner, 800, after(11));
        stay_again(&mut planner, free, 11);
        reads(&mut planner, 700, after(14));
        room(&planner, 14)
    };
    assert_eq!([second(100), second(99), second(40)], [FormRoom::Enough, barred(801, 700), barred(860, 700)]);
}

#[test]
fn a_form_that_needs_more_than_the_whole_device_after_two_short_stays_never_fits_until_it_is_named_anew() {
    let mut planner = noted(TOTAL);
    stay_again(&mut planner, 99, 10);
    assert_eq!(room(&planner, 13), FormRoom::Never);
    reads(&mut planner, TOTAL, after(14));
    assert_eq!((room(&planner, 14), directed(&mut planner, after(14))), (FormRoom::Never, vec![]));
    let mut larger = planner.clone();
    larger.supply(after(15), Supply::Came { device: PLACE, total: TOTAL + 1 });
    reads(&mut larger, TOTAL, after(15));
    assert_eq!(room(&larger, 15), barred(TOTAL + 1, TOTAL));
    planner.supply(after(15), Supply::Anew { hosting: held(1) });
    assert_eq!(room(&planner, 15), FormRoom::Enough);
}

#[test]
fn a_note_outlives_a_stay_that_no_reading_saw() {
    let mut planner = noted(700);
    reads(&mut planner, TOTAL, after(11));
    assert_eq!(directed(&mut planner, after(11)), [LOAD_FIRST]);
    planner.hear(after(12), Happening::Loaded { hosting: held(1) });
    gone(&mut planner, 1, after(13));
    reads(&mut planner, 700, after(14));
    assert_eq!(room(&planner, 14), barred(750, 700));
}

#[test]
fn what_a_barred_form_is_measured_against_counts_the_memory_of_another_model_there_at_what_was_measured() {
    let mut planner = priced(&[300, 100]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, 50, after(2));
    planner.direct(after(9));
    planner.hear(after(9), Happening::Unloaded { hosting: held(1) });
    reads(&mut planner, 700, after(10));
    landed(&mut planner, &[2], after(11));
    reads(&mut planner, 400, after(12));
    assert_eq!((weights(&planner), room(&planner, 12)), (vec![u64::MAX, 300], barred(750, 700)));
    reads(&mut planner, 449, after(13));
    assert_eq!(room(&planner, 13), barred(750, 749));
    reads(&mut planner, 450, after(14));
    assert_eq!(room(&planner, 14), FormRoom::Enough);
}

#[test]
fn a_form_that_a_dead_worker_took_with_it_from_a_short_device_ends_its_stay_as_one_that_was_short() {
    let lost = |free: u64| {
        let mut planner = priced(&[300]);
        landed(&mut planner, &[1], after(1));
        reads(&mut planner, free, after(2));
        planner.hear(after(3), Happening::Unloaded { hosting: held(1) });
        reads(&mut planner, 700, after(4));
        room(&planner, 4)
    };
    assert_eq!((lost(60), lost(100)), (barred(740, 700), FormRoom::Enough));
}

#[test]
fn forms_that_one_dead_worker_took_from_a_short_device_are_none_of_them_noted() {
    let mut planner = priced(&[300, 20]);
    landed(&mut planner, &[1, 2], after(1));
    reads(&mut planner, 0, after(2));
    for model in [2, 1] {
        planner.hear(after(3), Happening::Unloaded { hosting: held(model) });
    }
    reads(&mut planner, 700, after(4));
    assert_eq!(room(&planner, 4), FormRoom::Enough);
}

#[test]
fn a_form_that_the_device_cannot_be_granted_lacks_its_weight_and_the_tenth() {
    let mut planner = priced(&[300]);
    reads(&mut planner, 399, after(1));
    assert_eq!(room(&planner, 1), FormRoom::Short(RoomLacking { needs: 400, free: 399 }));
    reads(&mut planner, 20, after(2));
    assert_eq!(room(&planner, 2), FormRoom::Short(RoomLacking { needs: 400, free: 20 }));
    let mut enough = priced(&[300]);
    reads(&mut enough, 400, after(1));
    assert_eq!(room(&enough, 1), FormRoom::Enough);
}

#[test]
fn a_model_priced_again_at_the_same_size_is_still_asked_for_with_the_device_to_itself() {
    let mut planner = left_together(&[340, 60], [850, 150]);
    planner.supply(after(3), Supply::Priced { hosting: held(1), prices: priced_at(340) });
    reads(&mut planner, 875, after(4));
    planner.direct(after(4));
    assert_eq!(weights(&planner).first(), Some(&775));
}

fn loads_in_an_hour(flicker: u64) -> u32 {
    let mut seeded = Seeded::new(flicker);
    let mut planner = offered_by(8_000, &[5_000]);
    let (mut lies, mut loads) = (false, 0_u32);
    for second in 1..=3_600 {
        let now = after(second);
        let room = 7_700_u64.saturating_sub(seeded.below(flicker.saturating_add(1)));
        reads(&mut planner, if lies { room.saturating_sub(7_200) } else { room }, now);
        owes(&mut planner, 1, 1_000, now);
        for directive in directed(&mut planner, now) {
            lies = matches!(directive, Directive::Load { .. });
            loads = loads.saturating_add(u32::from(lies));
            let hosting = held(1);
            planner.hear(now, if lies { Happening::Loaded { hosting } } else { Happening::Unloaded { hosting } });
        }
    }
    loads
}

#[test]
fn a_form_that_did_not_fit_twice_is_not_loaded_again_as_free_memory_moves_by_less_than_what_was_missing() {
    assert_eq!([0, 20, 200, 299].map(loads_in_an_hour), [2; 4]);
}

#[test]
fn a_form_loaded_beside_a_model_that_weighs_less_than_it_is_told_at_is_asked_for_again_on_the_empty_device() {
    let mut planner = priced(&[300, 300]);
    landed(&mut planner, &[2], after(1));
    reads(&mut planner, 650, after(2));
    reads(&mut planner, 850, after(3));
    landed(&mut planner, &[1], after(4));
    gone(&mut planner, 2, after(5));
    reads(&mut planner, 20, after(6));
    gone(&mut planner, 1, after(7));
    for second in [8, 10_000] {
        reads(&mut planner, 950, after(second));
    }
    assert_eq!(room(&planner, 10_000), FormRoom::Enough);
}

pub(crate) fn priced_at(bytes: u64) -> Prices {
    let price = Price { size: 1, bytes, each: 1e-3, built: true };
    Prices { group: ModelGroup(0), searched: false, sizes: vec![price], load: LOAD, build: Duration::ZERO }
}

#[test]
fn a_model_named_anew_while_it_loads_with_the_device_to_itself_gives_back_all_that_it_was_granted() {
    let mut planner = left_together(&[340, 60], [850, 150]);
    reads(&mut planner, TOTAL, after(4));
    assert_eq!(directed(&mut planner, after(4)), [LOAD_FIRST]);
    planner.supply(after(5), Supply::Anew { hosting: held(1) });
    planner.hear(after(6), Happening::Unloaded { hosting: held(1) });
    reads(&mut planner, TOTAL, after(7));
    assert_eq!(weights(&planner).first(), Some(&850));
    owes(&mut planner, 1, 0, after(7));
    planner.supply(after(7), Supply::Priced { hosting: held(3), prices: priced_at(880) });
    owes(&mut planner, 3, 1_000, after(7));
    assert_eq!(directed(&mut planner, after(7)), [Directive::Load { hosting: held(3), size: 1 }]);
}

#[test]
fn a_model_named_anew_while_it_lies_there_is_noted_at_its_next_short_stay_and_not_confirmed() {
    let mut planner = noted(TOTAL);
    assert_eq!(directed(&mut planner, after(10)), [LOAD_FIRST]);
    planner.hear(after(10), Happening::Loaded { hosting: held(1) });
    planner.supply(after(11), Supply::Anew { hosting: held(1) });
    reads(&mut planner, 50, after(12));
    gone(&mut planner, 1, after(13));
    reads(&mut planner, TOTAL, after(14));
    assert_eq!(room(&planner, 14), FormRoom::Enough);
}

#[test]
fn a_form_noted_on_a_device_that_is_then_read_as_smaller_is_asked_for_again_there() {
    let mut planner = noted(TOTAL - 1);
    planner.supply(after(11), Supply::Came { device: PLACE, total: 900 });
    for second in [12, 10_000] {
        reads(&mut planner, 900, after(second));
    }
    assert_eq!(room(&planner, 10_000), FormRoom::Enough);
}

#[test]
fn a_form_whose_room_before_its_load_was_never_read_is_asked_for_again_at_the_next_reading() {
    let mut planner = priced(&[300, 300]);
    owes(&mut planner, 2, 1_000, after(1));
    planner.direct(after(1));
    planner.supply(after(2), Supply::Came { device: PLACE, total: 900 });
    reads(&mut planner, 900, after(2));
    owes(&mut planner, 1, 1_000, after(2));
    assert_eq!(directed(&mut planner, after(2)), [LOAD_FIRST]);
    planner.hear(after(3), Happening::Unloaded { hosting: held(2) });
    planner.hear(after(3), Happening::Loaded { hosting: held(1) });
    reads(&mut planner, 30, after(4));
    gone(&mut planner, 1, after(5));
    for second in [14, 10_000] {
        reads(&mut planner, 890, after(second));
    }
    assert_eq!(room(&planner, 10_000), FormRoom::Enough);
}

#[test]
fn a_form_lost_from_a_short_device_while_another_leaves_is_asked_for_alone_next() {
    let mut planner = priced(&[300, 300]);
    landed(&mut planner, &[1, 2], after(1));
    reads(&mut planner, 99, after(2));
    planner.release(held(2), after(3));
    planner.hear(after(4), Happening::Unloaded { hosting: held(1) });
    planner.hear(after(5), Happening::Unloaded { hosting: held(2) });
    for second in [6, 10_000] {
        reads(&mut planner, TOTAL, after(second));
    }
    planner.direct(after(10_000));
    assert_eq!(weights(&planner), [900, 900]);
}

#[test]
fn a_form_asked_for_alone_stays_so_when_a_reading_shows_what_its_leaving_gave_back() {
    let mut planner = priced(&[300, 300]);
    landed(&mut planner, &[1, 2], after(1));
    reads(&mut planner, 50, after(2));
    gone(&mut planner, 1, after(3));
    planner.direct(after(3));
    for second in [4, 10_000] {
        reads(&mut planner, 500, after(second));
    }
    planner.direct(after(10_000));
    assert!(weights(&planner).first() > Some(&800), "{:?}", weights(&planner));
}

#[test]
fn a_form_that_lies_on_a_device_lacks_no_room_there() {
    let mut planner = priced(&[300]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, 650, after(2));
    reads(&mut planner, 20, after(3));
    assert_eq!(room(&planner, 3), FormRoom::Enough);
}

#[test]
fn a_form_that_failed_beside_another_needs_no_more_than_was_free_then_on_the_device_to_itself() {
    let mut planner = priced(&[300, 100]);
    landed(&mut planner, &[2], after(1));
    reads(&mut planner, 900, after(2));
    owes(&mut planner, 1, 1_000, after(3));
    assert_eq!(directed(&mut planner, after(3)), [LOAD_FIRST]);
    planner.supply(after(4), Supply::Crowded { hosting: held(1), size: 1 });
    planner.hear(after(4), Happening::Unloaded { hosting: held(1) });
    reads(&mut planner, 900, after(5));
    reads(&mut planner, 500, after(10_000));
    assert_eq!(room(&planner, 10_000), FormRoom::Short(RoomLacking { needs: 900, free: 600 }));
}
