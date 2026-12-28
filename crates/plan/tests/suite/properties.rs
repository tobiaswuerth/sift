use std::time::Duration;

use sift_plan::planner::Reason;

use crate::world::{Guess, Interest, Truth, World};
use crate::{DESCRIBING, PAGE, RANKING, READING, TEXT, card, on, tenths};

const fn truth(size: u32, gigabyte_tenths: u64, a_second: f64, load: u64) -> Truth {
    Truth { size, bytes: tenths(gigabyte_tenths), a_second, load: Duration::from_secs(load) }
}

fn large(seed: u64) -> World {
    let card = card(0);
    World::new(seed)
        .device(card, tenths(240))
        .hosting(on(TEXT, card), truth(32, 54, 377_695.0, 4), Interest::Searched)
        .hosting(on(RANKING, card), truth(20, 20, 50_000.0, 3), Interest::Searched)
        .hosting(on(PAGE, card), truth(8, 38, 20.0, 5), Interest::Unsearched)
        .hosting(on(READING, card), truth(16, 101, 13_000.0, 8), Interest::Unsearched)
        .hosting(on(DESCRIBING, card), truth(2, 111, 1_500.0, 10), Interest::Unsearched)
}

#[test]
fn every_piece_of_work_is_done_once_and_no_load_leaves_less_than_a_tenth_free() {
    for seed in 0..2 {
        let mut world = large(seed);
        world.work(TEXT, 10_000_000, 40_000.0);
        world.work(PAGE, 500, 100.0);
        world.work(READING, 150_000, 1_300.0);
        world.work(DESCRIBING, 20_000, 100.0);
        world.run(Duration::from_secs(400));
        let done = [TEXT, PAGE, READING, DESCRIBING].map(|model| world.told.done.get(&model).copied().unwrap_or(0));
        assert_eq!((seed, done, &world.told.faults), (seed, [10_000_000, 500, 150_000, 20_000], &Vec::new()));
    }
}

#[test]
fn a_search_runs_before_any_bulk_call_that_waits_and_its_models_are_loaded_for_it() {
    let mut world = large(3);
    world.work(TEXT, 50_000_000, 200_000.0);
    world.run(Duration::from_secs(20));
    world.search(RANKING, Duration::from_secs(300));
    world.run(Duration::from_secs(20));
    assert_eq!((world.told.searched.len(), &world.told.faults), (1, &Vec::new()));
    assert!(world.told.loads.contains(&on(RANKING, card(0))), "{:?}", world.told.loads);
}

#[test]
fn when_another_program_takes_the_memory_idle_models_leave_and_the_reason_is_told() {
    let mut world = large(5);
    world.work(PAGE, 200, 40.0);
    world.run(Duration::from_secs(60));
    world.work(TEXT, 100_000_000, 400_000.0);
    world.run(Duration::from_secs(10));
    world.others(card(0), tenths(190));
    world.run(Duration::from_secs(10));
    let short = world.told.unloads.iter().filter(|(_, reason)| matches!(reason, Reason::Short { .. })).count();
    assert_eq!((short > 0, &world.told.faults), (true, &Vec::new()));
}

#[test]
fn the_same_seed_gives_the_same_calls_in_the_same_order() {
    let run = || {
        let mut world = large(11);
        world.work(TEXT, 3_000_000, 12_000.0);
        world.work(READING, 60_000, 500.0);
        world.work(DESCRIBING, 9_000, 40.0);
        world.run(Duration::from_secs(120));
        (world.told.calls, world.told.loads)
    };
    assert_eq!(run(), run());
}

#[test]
fn work_of_less_worth_waits_while_better_work_comes_and_is_reached_once_its_wait_outweighs_that() {
    let (card, exact) = (card(0), Guess { searched: false, off: 1.0 });
    let mut world = World::new(7)
        .device(card, tenths(180))
        .priced(on(READING, card), truth(16, 101, 13_000.0, 8), exact)
        .priced(on(DESCRIBING, card), truth(2, 111, 1_500.0, 10), exact);
    let mut waited = Vec::new();
    for round in 0..70_u32 {
        if round == 10 {
            world.work(DESCRIBING, 3_000, 24.0);
        }
        world.work(READING, 26_000, 10.0);
        world.run(Duration::from_secs(2));
        if round == 24 || round == 69 {
            waited.push(world.waiting(DESCRIBING));
        }
    }
    assert_eq!((waited, &world.told.faults), (vec![3_000, 0], &Vec::new()));
    let turns: Vec<_> = world.told.loads.iter().map(|hosting| hosting.model).collect();
    assert_eq!(turns, [READING, DESCRIBING, READING]);
}
