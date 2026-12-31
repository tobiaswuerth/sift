use crate::properties::{assert_settled_once, assert_tenth_kept_free};
use crate::wanting::assert_always_told;

const SCRIPTS: u64 = 40;
const QUARTER: u64 = SCRIPTS / 4;
const HALF: u64 = SCRIPTS / 2;

#[test]
fn every_call_of_many_random_scripts_is_settled_exactly_once() {
    assert_settled_once(0..SCRIPTS);
}

#[test]
fn many_random_scripts_on_a_full_card_never_hold_more_than_the_free_memory_less_a_tenth() {
    assert_tenth_kept_free(0..SCRIPTS);
}

#[test]
fn a_model_that_something_wants_is_always_told_of_in_the_first_quarter_of_the_random_scripts() {
    assert_always_told(0..QUARTER);
}

#[test]
fn a_model_that_something_wants_is_always_told_of_in_the_second_quarter_of_the_random_scripts() {
    assert_always_told(QUARTER..HALF);
}

#[test]
fn a_model_that_something_wants_is_always_told_of_in_the_third_quarter_of_the_random_scripts() {
    assert_always_told(HALF..HALF + QUARTER);
}

#[test]
fn a_model_that_something_wants_is_always_told_of_in_the_last_quarter_of_the_random_scripts() {
    assert_always_told(HALF + QUARTER..SCRIPTS);
}
