use crate::matrix::loads::{Guessed, Workload};
use crate::matrix::tables::MANY;
use crate::matrix::{AT_ONCE, Chosen, FROM_IDLE_OFTEN, HALF_MINUTE, IN_WAVES, SEEDS, assert_cell_holds};

const fn exact(workload: &'static Workload, seed: u64) -> Chosen {
    Chosen { workload, guessed: Guessed::Exact, seed }
}

const fn guessed(guessed: Guessed) -> Chosen {
    Chosen { workload: HALF_MINUTE, guessed, seed: SEEDS[0] }
}

#[test]
fn every_property_holds_on_eight_equal_cards_with_all_work_at_once() {
    assert_cell_holds(&MANY[2], exact(AT_ONCE, SEEDS[0]));
}

#[test]
fn every_property_holds_on_eight_equal_cards_with_work_in_waves() {
    assert_cell_holds(&MANY[2], exact(IN_WAVES, SEEDS[0]));
}

#[test]
fn every_property_holds_on_eight_equal_cards_with_work_in_waves_of_a_second_seed() {
    assert_cell_holds(&MANY[2], exact(IN_WAVES, SEEDS[1]));
}

#[test]
fn every_property_holds_on_eight_equal_cards_with_work_in_waves_of_a_third_seed() {
    assert_cell_holds(&MANY[2], exact(IN_WAVES, SEEDS[2]));
}

#[test]
fn every_property_holds_on_eight_equal_cards_with_searches_beside_work() {
    assert_cell_holds(&MANY[2], exact(HALF_MINUTE, SEEDS[0]));
}

#[test]
fn every_property_holds_on_eight_equal_cards_with_searches_from_idle() {
    assert_cell_holds(&MANY[2], exact(FROM_IDLE_OFTEN, SEEDS[0]));
}

#[test]
fn every_property_holds_on_eight_equal_cards_with_mixed_first_guesses() {
    assert_cell_holds(&MANY[2], guessed(Guessed::Mixed));
}

#[test]
fn every_property_holds_on_eight_equal_cards_with_loads_guessed_slow() {
    assert_cell_holds(&MANY[2], guessed(Guessed::Slow));
}

#[test]
fn every_property_holds_on_eight_equal_cards_with_loads_guessed_fast() {
    assert_cell_holds(&MANY[2], guessed(Guessed::Fast));
}

#[test]
fn every_property_holds_on_eight_equal_cards_with_weights_guessed_large() {
    assert_cell_holds(&MANY[2], guessed(Guessed::Large));
}

#[test]
fn every_property_holds_on_eight_equal_cards_with_weights_guessed_small() {
    assert_cell_holds(&MANY[2], guessed(Guessed::Small));
}

#[test]
fn every_property_holds_on_sixteen_equal_cards_with_all_work_at_once() {
    assert_cell_holds(&MANY[3], exact(AT_ONCE, SEEDS[0]));
}

#[test]
fn every_property_holds_on_sixteen_equal_cards_with_work_in_waves() {
    assert_cell_holds(&MANY[3], exact(IN_WAVES, SEEDS[0]));
}

#[test]
fn every_property_holds_on_sixteen_equal_cards_with_searches_beside_work() {
    assert_cell_holds(&MANY[3], exact(HALF_MINUTE, SEEDS[0]));
}

#[test]
fn every_property_holds_on_sixteen_equal_cards_with_searches_from_idle() {
    assert_cell_holds(&MANY[3], exact(FROM_IDLE_OFTEN, SEEDS[0]));
}

#[test]
fn every_property_holds_on_sixteen_equal_cards_with_mixed_first_guesses() {
    assert_cell_holds(&MANY[3], guessed(Guessed::Mixed));
}

#[test]
fn every_property_holds_on_sixteen_equal_cards_with_loads_guessed_fast() {
    assert_cell_holds(&MANY[3], guessed(Guessed::Fast));
}

#[test]
fn every_property_holds_on_sixteen_equal_cards_with_weights_guessed_large() {
    assert_cell_holds(&MANY[3], guessed(Guessed::Large));
}

#[test]
fn every_property_holds_on_sixteen_equal_cards_with_weights_guessed_small() {
    assert_cell_holds(&MANY[3], guessed(Guessed::Small));
}
