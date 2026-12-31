use crate::matrix::tables::{BARE, FILLED, LONE, MANY, MIXED};
use crate::matrix::{
    all_work_at_once, assert_holds, frequent_searches_beside_work, one_model_alone, other_guesses,
    other_seeds_and_models, rare_searches_beside_work, searches_from_idle, work_alone,
    work_in_waves_and_of_unequal_worth,
};

#[test]
fn every_property_holds_on_no_card_at_all_with_work_alone() {
    assert_holds(&BARE, work_alone);
}

#[test]
fn every_property_holds_on_no_card_at_all_with_frequent_searches_beside_work() {
    assert_holds(&BARE, frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_no_card_at_all_with_rare_searches_beside_work() {
    assert_holds(&BARE, rare_searches_beside_work);
}

#[test]
fn every_property_holds_on_no_card_at_all_with_searches_from_idle() {
    assert_holds(&BARE, searches_from_idle);
}

#[test]
fn every_property_holds_on_no_card_at_all_with_other_seeds_and_models() {
    assert_holds(&BARE, other_seeds_and_models);
}

#[test]
fn every_property_holds_on_no_card_at_all_with_wrong_first_guesses() {
    assert_holds(&BARE, other_guesses);
}

#[test]
fn every_property_holds_on_a_card_of_2_or_of_1024_with_work_alone() {
    assert_holds(&LONE, work_alone);
}

#[test]
fn every_property_holds_on_a_card_of_2_or_of_1024_with_frequent_searches_beside_work() {
    assert_holds(&LONE, frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_a_card_of_2_or_of_1024_with_rare_searches_beside_work() {
    assert_holds(&LONE, rare_searches_beside_work);
}

#[test]
fn every_property_holds_on_a_card_of_2_or_of_1024_with_searches_from_idle() {
    assert_holds(&LONE, searches_from_idle);
}

#[test]
fn every_property_holds_on_a_card_of_2_or_of_1024_with_other_seeds_and_models() {
    assert_holds(&LONE, other_seeds_and_models);
}

#[test]
fn every_property_holds_on_a_card_of_2_or_of_1024_with_wrong_first_guesses() {
    assert_holds(&LONE, other_guesses);
}

#[test]
fn every_property_holds_on_two_equal_cards_with_work_alone() {
    assert_holds(&MANY[..1], work_alone);
}

#[test]
fn every_property_holds_on_two_equal_cards_with_frequent_searches_beside_work() {
    assert_holds(&MANY[..1], frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_two_equal_cards_with_rare_searches_beside_work() {
    assert_holds(&MANY[..1], rare_searches_beside_work);
}

#[test]
fn every_property_holds_on_two_equal_cards_with_searches_from_idle() {
    assert_holds(&MANY[..1], searches_from_idle);
}

#[test]
fn every_property_holds_on_two_equal_cards_with_other_seeds_and_models() {
    assert_holds(&MANY[..1], other_seeds_and_models);
}

#[test]
fn every_property_holds_on_two_equal_cards_with_wrong_first_guesses() {
    assert_holds(&MANY[..1], other_guesses);
}

#[test]
fn every_property_holds_on_four_equal_cards_with_one_model_alone() {
    assert_holds(&MANY[1..2], one_model_alone);
}

#[test]
fn every_property_holds_on_four_equal_cards_with_all_work_at_once() {
    assert_holds(&MANY[1..2], all_work_at_once);
}

#[test]
fn every_property_holds_on_four_equal_cards_with_work_in_waves_and_of_unequal_worth() {
    assert_holds(&MANY[1..2], work_in_waves_and_of_unequal_worth);
}

#[test]
fn every_property_holds_on_four_equal_cards_with_frequent_searches_beside_work() {
    assert_holds(&MANY[1..2], frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_four_equal_cards_with_rare_searches_beside_work() {
    assert_holds(&MANY[1..2], rare_searches_beside_work);
}

#[test]
fn every_property_holds_on_four_equal_cards_with_searches_from_idle() {
    assert_holds(&MANY[1..2], searches_from_idle);
}

#[test]
fn every_property_holds_on_four_equal_cards_with_other_seeds_and_models() {
    assert_holds(&MANY[1..2], other_seeds_and_models);
}

#[test]
fn every_property_holds_on_four_equal_cards_with_wrong_first_guesses() {
    assert_holds(&MANY[1..2], other_guesses);
}

#[test]
fn every_property_holds_on_a_small_card_beside_a_large_one_with_work_alone() {
    assert_holds(&MIXED[..2], work_alone);
}

#[test]
fn every_property_holds_on_three_unlike_cards_with_work_alone() {
    assert_holds(&MIXED[2..], work_alone);
}

#[test]
fn every_property_holds_on_a_small_card_beside_a_large_one_with_frequent_searches_beside_work() {
    assert_holds(&MIXED[..2], frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_three_unlike_cards_with_frequent_searches_beside_work() {
    assert_holds(&MIXED[2..], frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_a_small_card_beside_a_large_one_with_rare_searches_beside_work() {
    assert_holds(&MIXED[..2], rare_searches_beside_work);
}

#[test]
fn every_property_holds_on_three_unlike_cards_with_rare_searches_beside_work() {
    assert_holds(&MIXED[2..], rare_searches_beside_work);
}

#[test]
fn every_property_holds_on_a_small_card_beside_a_large_one_with_searches_from_idle() {
    assert_holds(&MIXED[..2], searches_from_idle);
}

#[test]
fn every_property_holds_on_three_unlike_cards_with_searches_from_idle() {
    assert_holds(&MIXED[2..], searches_from_idle);
}

#[test]
fn every_property_holds_on_a_small_card_beside_a_large_one_with_other_seeds_and_models() {
    assert_holds(&MIXED[..2], other_seeds_and_models);
}

#[test]
fn every_property_holds_on_three_unlike_cards_with_other_seeds_and_models() {
    assert_holds(&MIXED[2..], other_seeds_and_models);
}

#[test]
fn every_property_holds_on_a_small_card_beside_a_large_one_with_wrong_first_guesses() {
    assert_holds(&MIXED[..2], other_guesses);
}

#[test]
fn every_property_holds_on_three_unlike_cards_with_wrong_first_guesses() {
    assert_holds(&MIXED[2..], other_guesses);
}

#[test]
fn every_property_holds_on_a_card_that_another_program_fills_almost_wholly_with_work_alone() {
    assert_holds(&FILLED, work_alone);
}

#[test]
fn every_property_holds_on_a_card_that_another_program_fills_almost_wholly_with_frequent_searches_beside_work() {
    assert_holds(&FILLED, frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_a_card_that_another_program_fills_almost_wholly_with_rare_searches_beside_work() {
    assert_holds(&FILLED, rare_searches_beside_work);
}

#[test]
fn every_property_holds_on_a_card_that_another_program_fills_almost_wholly_with_searches_from_idle() {
    assert_holds(&FILLED, searches_from_idle);
}

#[test]
fn every_property_holds_on_a_card_that_another_program_fills_almost_wholly_with_other_seeds_and_models() {
    assert_holds(&FILLED, other_seeds_and_models);
}

#[test]
fn every_property_holds_on_a_card_that_another_program_fills_almost_wholly_with_wrong_first_guesses() {
    assert_holds(&FILLED, other_guesses);
}
