pub(crate) mod checks;
pub(crate) mod findings;
pub(crate) mod loads;
pub(crate) mod run;
pub(crate) mod stays;
pub(crate) mod tables;
mod watch;

use checks::assert_properties;
use loads::{GUESSES, Guessed, Models, SETS, WORKLOADS, Workload};
use run::{Cell, outcome};
use tables::{BARE, CHURNING, FILLED, LONE, MANY, MIXED, Rig, SEVERAL, SINGLES, UNREAD};

pub(crate) const SEEDS: [u64; 3] = [1, 2, 3];
const SEEDED: &str = "searches every 30 s";

const fn exact(rig: &'static Rig, models: &'static Models, workload: &'static Workload, seed: u64) -> Cell {
    Cell { rig, models, workload, guessed: Guessed::Exact, seed }
}

const ALL_AT_ONCE: usize = 2;
const IDLE_OFTEN: usize = 10;
const EVERY_HALF_MINUTE: usize = 6;
const ALL_MODELS: usize = 3;
const SEARCH_MODELS: usize = 1;

pub(crate) const fn all_at_once(rig: &'static Rig, seed: u64) -> Cell {
    exact(rig, &SETS[ALL_MODELS], &WORKLOADS[ALL_AT_ONCE], seed)
}

pub(crate) const fn searched_beside_work(rig: &'static Rig, seed: u64) -> Cell {
    exact(rig, &SETS[ALL_MODELS], &WORKLOADS[EVERY_HALF_MINUTE], seed)
}

pub(crate) const fn searched_from_idle(rig: &'static Rig, seed: u64) -> Cell {
    exact(rig, &SETS[SEARCH_MODELS], &WORKLOADS[IDLE_OFTEN], seed)
}

const BESIDE_WORK: usize = 5;
const RARELY: usize = 7;
const FROM_IDLE: usize = 9;
const IN_WAVES_FROM: usize = 3;
const EVERY_400_SECONDS: usize = 8;

fn each_of(rig: &'static Rig, workloads: &'static [Workload]) -> Vec<Cell> {
    workloads.iter().map(|workload| exact(rig, &SETS[0], workload, SEEDS[0])).collect()
}

pub(crate) fn work_alone(rig: &'static Rig) -> Vec<Cell> {
    each_of(rig, &WORKLOADS[..BESIDE_WORK])
}

pub(crate) fn one_model_alone(rig: &'static Rig) -> Vec<Cell> {
    each_of(rig, &WORKLOADS[..ALL_AT_ONCE])
}

pub(crate) fn all_work_at_once(rig: &'static Rig) -> Vec<Cell> {
    each_of(rig, &WORKLOADS[ALL_AT_ONCE..IN_WAVES_FROM])
}

pub(crate) fn work_in_waves_and_of_unequal_worth(rig: &'static Rig) -> Vec<Cell> {
    each_of(rig, &WORKLOADS[IN_WAVES_FROM..BESIDE_WORK])
}

pub(crate) fn searches_every_two_minutes_beside_work(rig: &'static Rig) -> Vec<Cell> {
    each_of(rig, &WORKLOADS[RARELY..EVERY_400_SECONDS])
}

pub(crate) fn searches_every_400_seconds_beside_work(rig: &'static Rig) -> Vec<Cell> {
    each_of(rig, &WORKLOADS[EVERY_400_SECONDS..FROM_IDLE])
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

fn assert_replayed(cell: &Cell, findings: &mut Vec<String>) {
    let (first, again) = std::thread::scope(|scope| {
        let beside = scope.spawn(|| outcome(cell));
        (outcome(cell), beside.join())
    });
    match again {
        Ok(again) => assert_properties(cell, &first, &again, findings),
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

pub(crate) fn assert_holds(rigs: &'static [Rig], chosen: fn(&'static Rig) -> Vec<Cell>) {
    let mut findings = Vec::new();
    for cell in rigs.iter().flat_map(chosen) {
        assert_replayed(&cell, &mut findings);
    }
    assert_eq!(findings, Vec::<String>::new());
}

pub(crate) const AT_ONCE: &Workload = &WORKLOADS[ALL_AT_ONCE];
pub(crate) const IN_WAVES: &Workload = &WORKLOADS[3];
pub(crate) const HALF_MINUTE: &Workload = &WORKLOADS[EVERY_HALF_MINUTE];
pub(crate) const FROM_IDLE_OFTEN: &Workload = &WORKLOADS[IDLE_OFTEN];

#[derive(Clone, Copy)]
pub(crate) struct Chosen {
    pub(crate) workload: &'static Workload,
    pub(crate) guessed: Guessed,
    pub(crate) seed: u64,
}

pub(crate) fn assert_cell_holds(rig: &'static Rig, chosen: Chosen) {
    let Chosen { workload, guessed, seed } = chosen;
    let cell = Cell { rig, models: &SETS[0], workload, guessed, seed };
    let mut findings = Vec::new();
    assert_replayed(&cell, &mut findings);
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

#[test]
fn every_property_holds_from_no_card_to_a_terabyte_card_that_is_searched_beside_work() {
    assert_holds(&BARE, searched_now_and_then);
    assert_holds(&LONE, searched_now_and_then);
}

#[test]
fn every_property_holds_on_many_and_unlike_cards_that_are_searched_beside_work() {
    assert_holds(&MANY[..2], searched_now_and_then);
    assert_holds(&MIXED, searched_now_and_then);
}

#[test]
fn every_property_holds_on_a_card_that_another_program_fills_almost_wholly_and_that_is_searched_beside_work() {
    assert_holds(&FILLED, searched_now_and_then);
}
