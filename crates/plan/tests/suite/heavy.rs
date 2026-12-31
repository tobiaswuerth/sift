mod many;
mod scaling;
mod spread;

use crate::matrix::tables::{CHURNING, SEVERAL, SINGLES, UNREAD};
use crate::matrix::{
    all_work_at_once, assert_holds, frequent_searches_beside_work, one_model_alone, other_guesses,
    other_seeds_and_models, rare_searches_beside_work, searches_every_400_seconds_beside_work,
    searches_every_two_minutes_beside_work, searches_from_idle, work_alone, work_in_waves_and_of_unequal_worth,
};

#[test]
fn every_property_holds_on_one_small_card_with_work_alone() {
    assert_holds(&SINGLES[..3], work_alone);
}

#[test]
fn every_property_holds_on_one_small_card_with_frequent_searches_beside_work() {
    assert_holds(&SINGLES[..3], frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_one_small_card_with_rare_searches_beside_work() {
    assert_holds(&SINGLES[..3], rare_searches_beside_work);
}

#[test]
fn every_property_holds_on_one_small_card_with_searches_from_idle() {
    assert_holds(&SINGLES[..3], searches_from_idle);
}

#[test]
fn every_property_holds_on_one_small_card_with_other_seeds_and_models() {
    assert_holds(&SINGLES[..3], other_seeds_and_models);
}

#[test]
fn every_property_holds_on_one_small_card_with_wrong_first_guesses() {
    assert_holds(&SINGLES[..3], other_guesses);
}

#[test]
fn every_property_holds_on_one_large_card_with_work_alone() {
    assert_holds(&SINGLES[3..], work_alone);
}

#[test]
fn every_property_holds_on_one_large_card_with_frequent_searches_beside_work() {
    assert_holds(&SINGLES[3..], frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_one_large_card_with_rare_searches_beside_work() {
    assert_holds(&SINGLES[3..], rare_searches_beside_work);
}

#[test]
fn every_property_holds_on_one_large_card_with_searches_from_idle() {
    assert_holds(&SINGLES[3..], searches_from_idle);
}

#[test]
fn every_property_holds_on_one_large_card_with_other_seeds_and_models() {
    assert_holds(&SINGLES[3..], other_seeds_and_models);
}

#[test]
fn every_property_holds_on_one_large_card_with_wrong_first_guesses() {
    assert_holds(&SINGLES[3..], other_guesses);
}

#[test]
fn every_property_holds_on_two_large_cards_with_work_alone() {
    assert_holds(&SEVERAL[..2], work_alone);
}

#[test]
fn every_property_holds_on_two_large_cards_with_frequent_searches_beside_work() {
    assert_holds(&SEVERAL[..2], frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_two_large_cards_with_rare_searches_beside_work() {
    assert_holds(&SEVERAL[..2], rare_searches_beside_work);
}

#[test]
fn every_property_holds_on_two_large_cards_with_searches_from_idle() {
    assert_holds(&SEVERAL[..2], searches_from_idle);
}

#[test]
fn every_property_holds_on_two_large_cards_with_other_seeds_and_models() {
    assert_holds(&SEVERAL[..2], other_seeds_and_models);
}

#[test]
fn every_property_holds_on_two_large_cards_with_wrong_first_guesses() {
    assert_holds(&SEVERAL[..2], other_guesses);
}

#[test]
fn every_property_holds_on_a_twelve_and_a_four_with_work_alone() {
    assert_holds(&SEVERAL[2..3], work_alone);
}

#[test]
fn every_property_holds_on_a_twelve_and_a_four_with_frequent_searches_beside_work() {
    assert_holds(&SEVERAL[2..3], frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_a_twelve_and_a_four_with_rare_searches_beside_work() {
    assert_holds(&SEVERAL[2..3], rare_searches_beside_work);
}

#[test]
fn every_property_holds_on_a_twelve_and_a_four_with_searches_from_idle() {
    assert_holds(&SEVERAL[2..3], searches_from_idle);
}

#[test]
fn every_property_holds_on_a_twelve_and_a_four_with_other_seeds_and_models() {
    assert_holds(&SEVERAL[2..3], other_seeds_and_models);
}

#[test]
fn every_property_holds_on_a_twelve_and_a_four_with_wrong_first_guesses() {
    assert_holds(&SEVERAL[2..3], other_guesses);
}

#[test]
fn every_property_holds_on_three_cards_with_one_model_alone() {
    assert_holds(&SEVERAL[3..4], one_model_alone);
}

#[test]
fn every_property_holds_on_three_cards_with_all_work_at_once() {
    assert_holds(&SEVERAL[3..4], all_work_at_once);
}

#[test]
fn every_property_holds_on_three_cards_with_work_in_waves_and_of_unequal_worth() {
    assert_holds(&SEVERAL[3..4], work_in_waves_and_of_unequal_worth);
}

#[test]
fn every_property_holds_on_three_cards_with_frequent_searches_beside_work() {
    assert_holds(&SEVERAL[3..4], frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_three_cards_with_searches_every_two_minutes_beside_work() {
    assert_holds(&SEVERAL[3..4], searches_every_two_minutes_beside_work);
}

#[test]
fn every_property_holds_on_three_cards_with_searches_every_400_seconds_beside_work() {
    assert_holds(&SEVERAL[3..4], searches_every_400_seconds_beside_work);
}

#[test]
fn every_property_holds_on_three_cards_with_searches_from_idle() {
    assert_holds(&SEVERAL[3..4], searches_from_idle);
}

#[test]
fn every_property_holds_on_three_cards_with_other_seeds_and_models() {
    assert_holds(&SEVERAL[3..4], other_seeds_and_models);
}

#[test]
fn every_property_holds_on_three_cards_with_wrong_first_guesses() {
    assert_holds(&SEVERAL[3..4], other_guesses);
}

#[test]
fn every_property_holds_on_the_processor_with_and_without_a_card_with_work_alone() {
    assert_holds(&SEVERAL[4..], work_alone);
}

#[test]
fn every_property_holds_on_the_processor_with_and_without_a_card_with_frequent_searches_beside_work() {
    assert_holds(&SEVERAL[4..], frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_the_processor_with_and_without_a_card_with_rare_searches_beside_work() {
    assert_holds(&SEVERAL[4..], rare_searches_beside_work);
}

#[test]
fn every_property_holds_on_the_processor_with_and_without_a_card_with_searches_from_idle() {
    assert_holds(&SEVERAL[4..], searches_from_idle);
}

#[test]
fn every_property_holds_on_the_processor_with_and_without_a_card_with_other_seeds_and_models() {
    assert_holds(&SEVERAL[4..], other_seeds_and_models);
}

#[test]
fn every_property_holds_on_the_processor_with_and_without_a_card_with_wrong_first_guesses() {
    assert_holds(&SEVERAL[4..], other_guesses);
}

#[test]
fn every_property_holds_on_a_card_another_program_holds_part_of_with_work_alone() {
    assert_holds(&CHURNING[..3], work_alone);
}

#[test]
fn every_property_holds_on_a_card_another_program_holds_part_of_with_frequent_searches_beside_work() {
    assert_holds(&CHURNING[..3], frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_a_card_another_program_holds_part_of_with_rare_searches_beside_work() {
    assert_holds(&CHURNING[..3], rare_searches_beside_work);
}

#[test]
fn every_property_holds_on_a_card_another_program_holds_part_of_with_searches_from_idle() {
    assert_holds(&CHURNING[..3], searches_from_idle);
}

#[test]
fn every_property_holds_on_a_card_another_program_holds_part_of_with_other_seeds_and_models() {
    assert_holds(&CHURNING[..3], other_seeds_and_models);
}

#[test]
fn every_property_holds_on_a_card_another_program_holds_part_of_with_wrong_first_guesses() {
    assert_holds(&CHURNING[..3], other_guesses);
}

#[test]
fn every_property_holds_on_a_card_whose_memory_is_taken_and_given_back_with_work_alone() {
    assert_holds(&CHURNING[3..5], work_alone);
}

#[test]
fn every_property_holds_on_a_card_whose_memory_is_taken_and_given_back_with_frequent_searches_beside_work() {
    assert_holds(&CHURNING[3..5], frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_a_card_whose_memory_is_taken_and_given_back_with_rare_searches_beside_work() {
    assert_holds(&CHURNING[3..5], rare_searches_beside_work);
}

#[test]
fn every_property_holds_on_a_card_whose_memory_is_taken_and_given_back_with_searches_from_idle() {
    assert_holds(&CHURNING[3..5], searches_from_idle);
}

#[test]
fn every_property_holds_on_a_card_whose_memory_is_taken_and_given_back_with_other_seeds_and_models() {
    assert_holds(&CHURNING[3..5], other_seeds_and_models);
}

#[test]
fn every_property_holds_on_a_card_whose_memory_is_taken_and_given_back_with_wrong_first_guesses() {
    assert_holds(&CHURNING[3..5], other_guesses);
}

#[test]
fn every_property_holds_on_two_cards_of_which_one_is_taken_and_given_back_with_work_alone() {
    assert_holds(&CHURNING[5..6], work_alone);
}

#[test]
fn every_property_holds_on_two_cards_of_which_one_is_taken_and_given_back_with_frequent_searches_beside_work() {
    assert_holds(&CHURNING[5..6], frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_two_cards_of_which_one_is_taken_and_given_back_with_rare_searches_beside_work() {
    assert_holds(&CHURNING[5..6], rare_searches_beside_work);
}

#[test]
fn every_property_holds_on_two_cards_of_which_one_is_taken_and_given_back_with_searches_from_idle() {
    assert_holds(&CHURNING[5..6], searches_from_idle);
}

#[test]
fn every_property_holds_on_two_cards_of_which_one_is_taken_and_given_back_with_other_seeds_and_models() {
    assert_holds(&CHURNING[5..6], other_seeds_and_models);
}

#[test]
fn every_property_holds_on_two_cards_of_which_one_is_taken_and_given_back_with_wrong_first_guesses() {
    assert_holds(&CHURNING[5..6], other_guesses);
}

#[test]
fn every_property_holds_on_a_device_that_comes_or_goes_with_work_alone() {
    assert_holds(&CHURNING[6..], work_alone);
}

#[test]
fn every_property_holds_on_a_device_that_comes_or_goes_with_frequent_searches_beside_work() {
    assert_holds(&CHURNING[6..], frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_a_device_that_comes_or_goes_with_rare_searches_beside_work() {
    assert_holds(&CHURNING[6..], rare_searches_beside_work);
}

#[test]
fn every_property_holds_on_a_device_that_comes_or_goes_with_searches_from_idle() {
    assert_holds(&CHURNING[6..], searches_from_idle);
}

#[test]
fn every_property_holds_on_a_device_that_comes_or_goes_with_other_seeds_and_models() {
    assert_holds(&CHURNING[6..], other_seeds_and_models);
}

#[test]
fn every_property_holds_on_a_device_that_comes_or_goes_with_wrong_first_guesses() {
    assert_holds(&CHURNING[6..], other_guesses);
}

#[test]
fn every_property_holds_on_a_processor_whose_memory_is_not_read_with_work_alone() {
    assert_holds(&UNREAD, work_alone);
}

#[test]
fn every_property_holds_on_a_processor_whose_memory_is_not_read_with_frequent_searches_beside_work() {
    assert_holds(&UNREAD, frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_a_processor_whose_memory_is_not_read_with_rare_searches_beside_work() {
    assert_holds(&UNREAD, rare_searches_beside_work);
}

#[test]
fn every_property_holds_on_a_processor_whose_memory_is_not_read_with_searches_from_idle() {
    assert_holds(&UNREAD, searches_from_idle);
}

#[test]
fn every_property_holds_on_a_processor_whose_memory_is_not_read_with_other_seeds_and_models() {
    assert_holds(&UNREAD, other_seeds_and_models);
}

#[test]
fn every_property_holds_on_a_processor_whose_memory_is_not_read_with_wrong_first_guesses() {
    assert_holds(&UNREAD, other_guesses);
}
