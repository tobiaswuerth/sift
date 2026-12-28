mod checks;
mod findings;
mod loads;
mod run;
mod tables;
mod watch;

use checks::assert_properties;
use loads::{GUESSES, Guessed, Models, SETS, WORKLOADS, Workload};
use run::{Cell, outcome};
use tables::{CHURNING, Rig, SEVERAL, SINGLES, UNREAD};

const SEEDS: [u64; 3] = [1, 2, 3];
const SEEDED: &str = "searches every 30 s";

const fn exact(rig: &'static Rig, models: &'static Models, workload: &'static Workload, seed: u64) -> Cell {
    Cell { rig, models, workload, guessed: Guessed::Exact, seed }
}

const BESIDE_WORK: usize = 5;
const RARELY: usize = 7;
const FROM_IDLE: usize = 9;

fn each_of(rig: &'static Rig, workloads: &'static [Workload]) -> Vec<Cell> {
    workloads.iter().map(|workload| exact(rig, &SETS[0], workload, SEEDS[0])).collect()
}

fn work_alone(rig: &'static Rig) -> Vec<Cell> {
    each_of(rig, &WORKLOADS[..BESIDE_WORK])
}

fn frequent_searches_beside_work(rig: &'static Rig) -> Vec<Cell> {
    each_of(rig, &WORKLOADS[BESIDE_WORK..RARELY])
}

fn rare_searches_beside_work(rig: &'static Rig) -> Vec<Cell> {
    each_of(rig, &WORKLOADS[RARELY..FROM_IDLE])
}

fn searches_from_idle(rig: &'static Rig) -> Vec<Cell> {
    each_of(rig, &WORKLOADS[FROM_IDLE..])
}

fn other_seeds_and_models(rig: &'static Rig) -> Vec<Cell> {
    let mut cells = Vec::new();
    for workload in WORKLOADS.iter().filter(|workload| workload.name == SEEDED) {
        cells.extend(SEEDS.iter().skip(1).map(|seed| exact(rig, &SETS[0], workload, *seed)));
        cells.extend(SETS.iter().skip(1).map(|models| exact(rig, models, workload, SEEDS[0])));
    }
    cells
}

fn other_guesses(rig: &'static Rig) -> Vec<Cell> {
    let guessed = |workload, guessed| Cell { rig, models: &SETS[0], workload, guessed, seed: SEEDS[0] };
    let searched = WORKLOADS.iter().filter(|workload| workload.name == SEEDED);
    searched.flat_map(|workload| GUESSES.map(|one| guessed(workload, one))).collect()
}

fn assert_holds(rigs: &'static [Rig], chosen: fn(&'static Rig) -> Vec<Cell>) {
    let mut findings = Vec::new();
    for cell in rigs.iter().flat_map(chosen) {
        assert_properties(&cell, &outcome(&cell), &outcome(&cell), &mut findings);
    }
    assert_eq!(findings, Vec::<String>::new());
}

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
fn every_property_holds_on_three_cards_with_work_alone() {
    assert_holds(&SEVERAL[3..4], work_alone);
}

#[test]
fn every_property_holds_on_three_cards_with_frequent_searches_beside_work() {
    assert_holds(&SEVERAL[3..4], frequent_searches_beside_work);
}

#[test]
fn every_property_holds_on_three_cards_with_rare_searches_beside_work() {
    assert_holds(&SEVERAL[3..4], rare_searches_beside_work);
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
