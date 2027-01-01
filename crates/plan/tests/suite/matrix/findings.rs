use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::hosting::{Hosting, ModelGroup, ModelId};
use sift_plan::prices::{Price, Prices};
use sift_plan::shifts::{MOST_SHIFTS, Shift, replanned};
use sift_plan::situation::Standings;

use crate::world::{Event, Guess, Interest, Truth, World, group_of, offer};
use crate::{PAGE, RANKING, READING, Sketch, TEXT, card, on, tenths};

const EXACT_SEARCHED: Guess = Guess { searched: true, off: 1.0 };
const EXACT_BULK: Guess = Guess { searched: false, off: 1.0 };

const fn truth(size: u32, gigabyte_tenths: u64, a_second: f64, load: u64) -> Truth {
    Truth { size, bytes: tenths(gigabyte_tenths), a_second, load: Duration::from_secs(load) }
}

pub(crate) fn offered(world: &mut World, hosting: Hosting, interest: Interest, grades: &[Truth]) {
    let price = |truth: &Truth| Price { size: truth.size, bytes: truth.bytes, each: 1.0 / truth.a_second, built: true };
    let load = grades.iter().map(|truth| truth.load).max().unwrap_or_default();
    let group = group_of(hosting.model);
    let prices = Prices {
        group,
        searched: interest == Interest::Searched,
        sizes: grades.iter().map(price).collect(),
        load,
        build: Duration::ZERO,
    };
    offer(world, hosting, grades.to_vec(), prices);
}

fn loads_of(world: &World, model: ModelId) -> Vec<u32> {
    let of = |(_, event): &(Moment, Event)| match event {
        Event::Load(hosting, size) if hosting.model == model => Some(*size),
        Event::Load(..) | Event::Refused(..) | Event::Unload(..) | Event::Began(..) | Event::Changed | Event::Asked => {
            None
        }
    };
    world.told.events.iter().filter_map(of).collect()
}

#[test]
fn a_model_that_has_just_loaded_is_not_unloaded_and_loaded_again_at_the_same_size_with_nothing_run_between() {
    let card = card(0);
    let mut world = World::new(1).device(card, tenths(80));
    world.pace.rows = [(TEXT, 16_250), (READING, 3_250)].into();
    offered(
        &mut world,
        on(TEXT, card),
        Interest::Unsearched,
        &[truth(8, 17, 150_000.0, 2), truth(16, 30, 260_000.0, 3)],
    );
    offered(&mut world, on(READING, card), Interest::Unsearched, &[truth(4, 50, 6_000.0, 6)]);
    world.work(TEXT, 2_000_000, 100.0);
    world.work(READING, 130_000, 100.0);
    world.run(Duration::from_secs(150));
    assert_eq!(loads_of(&world, READING), [4]);
}

#[test]
fn a_search_takes_the_card_from_a_searched_model_that_only_has_bulk_work() {
    let card = card(0);
    let mut world = World::new(1)
        .device(card, tenths(40))
        .priced(on(TEXT, card), truth(8, 20, 1_000.0, 2), EXACT_SEARCHED)
        .priced(on(RANKING, card), truth(10, 20, 1_000.0, 2), EXACT_SEARCHED);
    world.work(TEXT, 100_000, 100.0);
    world.search(TEXT, Duration::from_secs(300));
    world.run(Duration::from_secs(10));
    world.search(RANKING, Duration::from_secs(300));
    world.run(Duration::from_secs(120));
    let answers: Vec<bool> = world.told.searched.iter().map(|took| *took < Duration::from_secs(15)).collect();
    assert_eq!(answers, [true, true], "{:?}", world.told.searched);
}

#[test]
fn a_model_that_a_search_waits_for_is_not_loaded_anew_at_a_larger_size_before_it_answers() {
    let card = card(0);
    let mut world = World::new(1).device(card, tenths(40));
    let text = [truth(8, 17, 150_000.0, 2), truth(16, 30, 260_000.0, 3), truth(32, 54, 377_000.0, 4)];
    offered(&mut world, on(TEXT, card), Interest::Searched, &text);
    offered(
        &mut world,
        on(RANKING, card),
        Interest::Searched,
        &[truth(10, 9, 30_000.0, 3), truth(20, 20, 50_000.0, 3)],
    );
    world.search(TEXT, Duration::ZERO);
    world.search(RANKING, Duration::from_secs(300));
    world.run(Duration::from_secs(30));
    let first: Vec<u32> = loads_of(&world, RANKING).into_iter().take(2).collect();
    assert_eq!((first, world.told.searched.len()), (vec![10], 2), "{:?}", world.told.events);
}

#[test]
fn bulk_work_that_finds_no_room_beside_a_searched_model_waits_for_the_end_of_its_stay_and_is_then_done() {
    let card = card(0);
    let mut world = World::new(1)
        .device(card, tenths(40))
        .priced(on(TEXT, card), truth(8, 20, 1_000.0, 2), EXACT_SEARCHED)
        .priced(on(PAGE, card), truth(4, 20, 20.0, 4), EXACT_BULK);
    world.search(TEXT, Duration::from_secs(300));
    world.run(Duration::from_secs(5));
    world.work(PAGE, 200, 100.0);
    world.run(Duration::from_secs(290));
    assert_eq!(world.told.done.get(&PAGE), None, "{:?}", world.told.events);
    world.run(Duration::from_secs(60));
    assert_eq!(world.told.done.get(&PAGE), Some(&200), "{:?}", world.told.events);
}

#[test]
fn no_bulk_call_begins_on_a_device_while_the_model_of_a_waiting_search_loads_there() {
    let card = card(0);
    let mut world = World::new(1)
        .device(card, tenths(240))
        .priced(on(TEXT, card), truth(8, 20, 4_096.0, 2), EXACT_SEARCHED)
        .priced(on(RANKING, card), truth(10, 20, 4_096.0, 3), EXACT_SEARCHED);
    world.work(TEXT, 100_000, 100.0);
    world.run(Duration::from_secs(5));
    world.search(RANKING, Duration::from_secs(300));
    world.run(Duration::from_secs(10));
    assert_eq!(world.told.delayed, Vec::<String>::new());
}

#[test]
fn a_model_that_takes_more_memory_than_it_was_priced_at_is_tried_twice_and_not_again() {
    let card = card(0);
    let mut world = World::new(1).device(card, tenths(40));
    let grades = [truth(8, 38, 1_000.0, 2)];
    let price = Price { size: 8, bytes: tenths(4), each: 1e-3, built: true };
    let prices = Prices {
        group: ModelGroup(0),
        searched: false,
        sizes: vec![price],
        load: Duration::from_secs(2),
        build: Duration::ZERO,
    };
    offer(&mut world, on(TEXT, card), grades.to_vec(), prices);
    world.work(TEXT, 1_000_000, 100.0);
    world.run(Duration::from_secs(300));
    assert_eq!(loads_of(&world, TEXT), [8, 8], "{} calls ran", world.told.calls.len());
}

#[test]
fn the_search_for_a_better_plan_ends_before_its_count_does() {
    let (large, small) = (card(0), card(1));
    let mut sketch = Sketch::new()
        .device(large, tenths(108))
        .device(small, tenths(36))
        .footing(on(TEXT, large), 8, [1.7, 150_000.0, 4.005])
        .footing(on(TEXT, large), 32, [5.4, 377_000.0, 0.0])
        .footing(on(TEXT, small), 16, [3.0, 260_000.0, 0.0])
        .footing(on(READING, large), 4, [5.0, 6_000.0, 7.0])
        .footing(on(RANKING, large), 20, [2.0, 50_000.0, 0.0])
        .footing(on(RANKING, small), 10, [0.9, 30_000.0, 3.0])
        .backlog(TEXT, 256, 256.0)
        .backlog(READING, 78_000, 100.0)
        .backlog(RANKING, 256, 256.0)
        .sought(TEXT)
        .sought(RANKING);
    for hosting in [(TEXT, large, 32), (TEXT, small, 16), (RANKING, large, 20)] {
        sketch.situation.loaded.insert(on(hosting.0, hosting.1), hosting.2);
    }
    let standings = Standings::of(&sketch.situation.loaded);
    let planned = replanned(&sketch.situation, &standings, 0.1);
    let shown: Vec<Shift> = planned.shifts.iter().copied().take(4).collect();
    assert_eq!(planned.shifts.len().min(MOST_SHIFTS - 1), planned.shifts.len(), "{shown:?}");
}
