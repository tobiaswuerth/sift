use sift_plan::ledger::FormRoom;
use sift_plan::lodgings::Supply;
use sift_plan::planner::{Happening, Planner};

use crate::marks::{barred, noted, priced_at, room};
use crate::refusals::LOAD_FIRST;
use crate::weighing::{PLACE, TOTAL, after, directed, gone, held, landed, owes, priced, reads, weights};

fn dies(planner: &mut Planner, second: u64) {
    planner.supply(after(second), Supply::Unread { device: PLACE });
}

#[test]
fn no_load_is_ordered_on_a_device_that_is_no_longer_read_until_it_is_read_again() {
    let mut planner = priced(&[300]);
    owes(&mut planner, 1, 1_000, after(1));
    dies(&mut planner, 1);
    assert_eq!(directed(&mut planner, after(1)), []);
    assert_eq!(directed(&mut planner, after(10_000)), []);
    reads(&mut planner, TOTAL, after(10_001));
    assert_eq!(directed(&mut planner, after(10_001)), [LOAD_FIRST]);
}

#[test]
fn no_load_of_a_form_without_a_weight_is_ordered_on_a_device_that_is_no_longer_read() {
    let mut planner = priced(&[]);
    planner.supply(after(1), Supply::Priced { hosting: held(1), prices: priced_at(0) });
    owes(&mut planner, 1, 1_000, after(1));
    dies(&mut planner, 1);
    assert_eq!(directed(&mut planner, after(1)), []);
}

#[test]
fn what_lies_on_a_device_that_was_short_when_it_was_last_read_stays_while_it_is_not_read() {
    let mut planner = priced(&[300]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, 50, after(2));
    dies(&mut planner, 3);
    assert_eq!(directed(&mut planner, after(10_000)), []);
    reads(&mut planner, 50, after(10_001));
    assert_ne!(directed(&mut planner, after(10_001)), []);
}

#[test]
fn nothing_is_weighed_across_a_time_in_which_the_device_was_not_read() {
    let mut planner = priced(&[300]);
    reads(&mut planner, TOTAL, after(0));
    landed(&mut planner, &[1], after(1));
    dies(&mut planner, 2);
    reads(&mut planner, 200, after(3));
    assert_eq!(weights(&planner), [300]);
    let mut read = priced(&[300]);
    landed(&mut read, &[1], after(1));
    reads(&mut read, 200, after(3));
    assert_eq!(weights(&read), [800]);
}

#[test]
fn a_model_that_leaves_a_device_that_is_not_read_ends_its_stay_without_a_note() {
    let mut planner = priced(&[300]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, 50, after(2));
    dies(&mut planner, 3);
    gone(&mut planner, 1, after(4));
    reads(&mut planner, 900, after(5));
    assert_eq!(room(&planner, 5), FormRoom::Enough);
}

#[test]
fn a_note_stands_over_a_time_in_which_the_device_was_not_read() {
    let mut planner = noted(700);
    dies(&mut planner, 11);
    reads(&mut planner, 749, after(12));
    assert_eq!(room(&planner, 12), barred(750, 749));
}

#[test]
fn a_model_that_left_gives_back_no_more_than_it_weighed() {
    let mut planner = priced(&[300, 300]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, 700, after(2));
    reads(&mut planner, 300, after(3));
    planner.release(held(1), after(4));
    planner.hear(after(4), Happening::Unloaded { hosting: held(1) });
    reads(&mut planner, 600, after(5));
    assert_eq!(weights(&planner).first(), Some(&300));
}
