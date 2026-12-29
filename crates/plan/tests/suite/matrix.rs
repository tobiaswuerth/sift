mod checks;
mod findings;
mod loads;
mod run;
pub(crate) mod tables;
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

pub(crate) fn work_alone(rig: &'static Rig) -> Vec<Cell> {
    each_of(rig, &WORKLOADS[..BESIDE_WORK])
}

pub(crate) fn frequent_searches_beside_work(rig: &'static Rig) -> Vec<Cell> {
    each_of(rig, &WORKLOADS[BESIDE_WORK..RARELY])
}

pub(crate) fn rare_searches_beside_work(rig: &'static Rig) -> Vec<Cell> {
    each_of(rig, &WORKLOADS[RARELY..FROM_IDLE])
}

pub(crate) fn searches_from_idle(rig: &'static Rig) -> Vec<Cell> {
    each_of(rig, &WORKLOADS[FROM_IDLE..])
}

pub(crate) fn other_seeds_and_models(rig: &'static Rig) -> Vec<Cell> {
    let mut cells = Vec::new();
    for workload in WORKLOADS.iter().filter(|workload| workload.name == SEEDED) {
        cells.extend(SEEDS.iter().skip(1).map(|seed| exact(rig, &SETS[0], workload, *seed)));
        cells.extend(SETS.iter().skip(1).map(|models| exact(rig, models, workload, SEEDS[0])));
    }
    cells
}

pub(crate) fn other_guesses(rig: &'static Rig) -> Vec<Cell> {
    let guessed = |workload, guessed| Cell { rig, models: &SETS[0], workload, guessed, seed: SEEDS[0] };
    let searched = WORKLOADS.iter().filter(|workload| workload.name == SEEDED);
    searched.flat_map(|workload| GUESSES.map(|one| guessed(workload, one))).collect()
}

pub(crate) fn assert_holds(rigs: &'static [Rig], chosen: fn(&'static Rig) -> Vec<Cell>) {
    let mut findings = Vec::new();
    for cell in rigs.iter().flat_map(chosen) {
        assert_properties(&cell, &outcome(&cell), &outcome(&cell), &mut findings);
    }
    assert_eq!(findings, Vec::<String>::new());
}

fn searched_now_and_then(rig: &'static Rig) -> Vec<Cell> {
    let searched = WORKLOADS.iter().filter(|workload| workload.name == SEEDED);
    searched.map(|workload| exact(rig, &SETS[0], workload, SEEDS[0])).collect()
}

#[test]
fn every_property_holds_on_one_card_that_is_searched_beside_work() {
    assert_holds(&SINGLES[2..6], searched_now_and_then);
}

#[test]
fn every_property_holds_on_several_cards_that_are_searched_beside_work() {
    assert_holds(&SEVERAL[..3], searched_now_and_then);
}

#[test]
fn every_property_holds_on_three_cards_and_on_the_processor_that_are_searched_beside_work() {
    assert_holds(&SEVERAL[3..], searched_now_and_then);
}

#[test]
fn every_property_holds_on_devices_that_change_while_they_are_searched_beside_work() {
    assert_holds(&CHURNING[5..], searched_now_and_then);
}

#[test]
fn every_property_holds_on_a_processor_whose_memory_is_not_read_that_is_searched_beside_work() {
    assert_holds(&UNREAD, searched_now_and_then);
}

#[test]
fn every_property_holds_on_a_card_with_wrong_first_guesses() {
    assert_holds(&SINGLES[4..5], other_guesses);
}
