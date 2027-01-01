use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::hosting::Hosting;
use sift_plan::reckoning::{Directive, due, reckoned};
use sift_plan::shifts::{Replanned, replanned};
use sift_plan::situation::Standings;
use sift_testkit::seeded::Seeded;

use crate::matrix::checks::copies_in_vain;
use crate::matrix::findings::offered;
use crate::matrix::run::truth;
use crate::matrix::tables::{HUGE, MAKES, Make};
use crate::world::{Event, Interest, Truth, World};
use crate::{DESCRIBING, PAGE, RANKING, READING, Sketch, TEXT, card, on, tenths};

const BUDGET: u64 = tenths(216);
const ONE_CALL: u64 = 8;
const FIVE_CALLS: u64 = 40;
const MACHINES: u64 = 6;
const WAVES: u32 = 2;
const TRIED: usize = 19;

fn equal_cards(count: u32) -> Sketch {
    let mut sketch = Sketch::new();
    for number in 0..count {
        sketch = sketch.device(card(number), BUDGET);
        for make in &MAKES {
            for grade in make.grades {
                let gigabytes = Duration::from_millis(grade.tenths.saturating_mul(100)).as_secs_f64();
                let shape = [gigabytes, grade.a_second, Duration::from_secs(grade.load).as_secs_f64()];
                sketch = sketch.footing(on(make.model, card(number)), grade.size, shape);
            }
        }
    }
    sketch
}

fn told_apart(mut sketch: Sketch) -> Sketch {
    for (more, budget) in (0..).zip(sketch.situation.budgets.values_mut()) {
        *budget = budget.saturating_add(more);
    }
    sketch
}

fn planned(sketch: &Sketch) -> Replanned {
    replanned(&sketch.situation, &Standings::default(), 0.0)
}

#[test]
fn a_plan_tries_a_place_once_however_many_empty_cards_are_alike() {
    let tried = |count: u32| {
        let mut sketch = equal_cards(count).backlog(PAGE, ONE_CALL, 1.0);
        for number in 0..count {
            ready_after(&mut sketch, on(READING, card(number)), f64::from(number));
        }
        planned(&sketch).tried
    };
    assert_eq!([tried(3), tried(4), tried(8), tried(16)], [TRIED; 4]);
}

#[test]
fn of_two_empty_cards_the_faster_one_is_tried_too_and_of_two_equal_ones_the_one_that_is_not_filled() {
    let (slow, fast) = (on(PAGE, card(0)), on(PAGE, card(1)));
    let two = |each: [f64; 2]| {
        let sketch =
            Sketch::new().device(card(0), tenths(120)).device(card(1), tenths(120)).backlog(PAGE, ONE_CALL, 1.0);
        sketch.footing(slow, 8, [3.8, each[0], 5.0]).footing(fast, 8, [3.8, each[1], 5.0])
    };
    let asked =
        |sketch: &Sketch| due(&sketch.situation, &replanned(&sketch.situation, &Standings::default(), 0.1).standings);
    let there = [Directive::Load { hosting: fast, size: 8 }];
    assert_eq!(asked(&two([19.0, 20.0])), there);
    let reading = on(READING, card(0));
    let mut filled = two([20.0, 20.0]).footing(reading, 16, [10.1, 13.0, 8.0]);
    ready_after(&mut filled, reading, 0.2);
    filled.situation.loaded.insert(reading, 16);
    assert_eq!(asked(&filled), there);
}

#[test]
fn a_plan_tries_no_place_for_a_model_that_nothing_waits_for() {
    let mut alone = equal_cards(1).backlog(PAGE, ONE_CALL, 1.0).backlog(TEXT, 0, 0.0);
    let beside = planned(&alone);
    alone.situation.footings.retain(|hosting, _| hosting.model == PAGE);
    assert_eq!(beside, planned(&alone));
    alone = alone.footing(on(RANKING, card(0)), 10, [0.9, 30_000.0, 2.0]);
    alone.situation.loaded.insert(on(RANKING, card(0)), 10);
    let remembered = Standings::default().with(on(TEXT, card(0)), 8);
    let after_a_wave = replanned(&alone.situation, &remembered, 0.0);
    assert_eq!([planned(&alone).tried, after_a_wave.tried], [beside.tried; 2]);
}

#[test]
fn cards_that_are_alike_get_the_plan_that_they_would_get_if_each_were_tried() {
    for seed in 0..12 {
        let mut seeded = Seeded::new(seed);
        let count = u32::try_from(seeded.below(4)).unwrap_or(0).saturating_add(2);
        let mut sketch = equal_cards(count);
        for make in &MAKES {
            let units = seeded.below(make.row.saturating_mul(400));
            if seeded.below(2) > 0 {
                sketch = sketch.backlog(make.model, units, 10.0);
            }
        }
        if seeded.below(2) > 0 {
            sketch = sketch.sought(TEXT);
        }
        if seeded.below(2) > 0 {
            sketch.situation.loaded.insert(on(READING, card(0)), 16);
        }
        let alike = planned(&sketch);
        let each = planned(&told_apart(sketch));
        assert_eq!((seed, alike.standings, alike.reckoned), (seed, each.standings, each.reckoned));
    }
}

#[test]
fn a_wave_of_five_calls_gets_no_more_copies_than_it_has_calls_before_any_call_has_run() {
    let mut sketch = equal_cards(16).backlog(PAGE, FIVE_CALLS, 50.0);
    sketch.situation.footings.values_mut().for_each(|footings| footings.retain(|footing| footing.size == 8));
    assert_eq!(planned(&sketch).reckoned.loads, 5);
    sketch.situation.calls.insert(PAGE, FIVE_CALLS);
    assert_eq!(planned(&sketch).reckoned.loads, 1);
}

#[test]
fn a_search_is_answered_by_one_copy_however_many_cards_are_free() {
    let mut sketch = equal_cards(16).backlog(RANKING, 256, 1.0).sought(RANKING);
    sketch.situation.backlogs.values_mut().for_each(|backlog| backlog.searches = backlog.units);
    assert_eq!(planned(&sketch).reckoned.loads, 1);
}

fn ready_after(sketch: &mut Sketch, hosting: Hosting, wait: f64) {
    for footing in sketch.situation.footings.get_mut(&hosting).into_iter().flatten() {
        footing.ready = Duration::from_secs_f64(wait);
    }
}

#[test]
fn copies_remembered_from_a_wave_are_not_loaded_for_the_next_one_that_a_single_call_carries() {
    let mut sketch = Sketch::new().backlog(PAGE, FIVE_CALLS, 50.0);
    let mut remembered = Standings::default();
    for (number, load) in [(0, 5.002), (1, 5.02), (2, 5.03)] {
        let place = on(PAGE, card(number));
        sketch = sketch.device(card(number), BUDGET).footing(place, 8, [3.8, 20.0, load]);
        remembered = remembered.with(place, 8);
    }
    sketch.situation.calls.insert(PAGE, FIVE_CALLS);
    let again = replanned(&sketch.situation, &remembered, 0.0);
    let load = Directive::Load { hosting: on(PAGE, card(0)), size: 8 };
    assert_eq!(due(&sketch.situation, &again.standings), [load]);
}

#[test]
fn a_model_at_work_is_not_carried_to_another_card_that_ends_no_sooner() {
    let (here, there, reading) = (on(TEXT, card(0)), on(TEXT, card(1)), on(READING, card(0)));
    let mut shifted = Vec::new();
    for waited in 0..20_u32 {
        let mut sketch = Sketch::new()
            .device(card(0), tenths(108))
            .device(card(1), tenths(36))
            .footing(here, 16, [3.0, 260_000.0, 3.025])
            .footing(there, 16, [3.0, 260_000.0, 3.0])
            .footing(reading, 8, [7.5, 9.5, 7.0])
            .backlog(TEXT, 360_784, 100.0)
            .backlog(READING, 26, 100.0);
        ready_after(&mut sketch, here, 0.0);
        ready_after(&mut sketch, reading, f64::from(waited).mul_add(0.0917, 3.0));
        sketch.situation.loaded.extend([(here, 16), (reading, 8)]);
        let held = Standings::of(&sketch.situation.loaded);
        shifted.extend(replanned(&sketch.situation, &held, 0.0).shifts);
    }
    assert_eq!(shifted, []);
}

#[test]
fn a_copy_that_ran_no_call_yet_keeps_its_size_and_may_change_it_after_its_first_call() {
    let place = on(TEXT, card(0));
    let mut sketch = Sketch::new()
        .device(card(0), BUDGET)
        .footing(place, 8, [1.7, 150_000.0, 2.0])
        .footing(place, 32, [5.4, 377_000.0, 4.0])
        .backlog(TEXT, 40_000_000, 100.0);
    ready_after(&mut sketch, place, 0.0);
    sketch.situation.loaded.insert(place, 8);
    let larger = Standings::default().with(place, 32);
    let resized = [Directive::Unload { hosting: place }, Directive::Load { hosting: place, size: 32 }];
    assert_eq!(due(&sketch.situation, &larger), resized);
    sketch.situation.unused.insert(place);
    assert_eq!(due(&sketch.situation, &larger), []);
}

#[test]
fn a_plan_made_again_keeps_the_size_it_chose_for_a_copy_that_lies_there_in_another() {
    let place = on(TEXT, card(0));
    let mut sketch = Sketch::new()
        .device(card(0), BUDGET)
        .footing(place, 8, [1.7, 100_000.0, 2.0])
        .footing(place, 32, [5.4, 107_000.0, 2.0])
        .backlog(TEXT, 10_000_000, 100.0);
    ready_after(&mut sketch, place, 0.0);
    sketch.situation.loaded.insert(place, 8);
    let chosen = Standings::default().with(place, 32);
    assert_eq!(replanned(&sketch.situation, &chosen, 0.1).standings, chosen);
}

#[test]
fn a_plan_may_change_the_size_of_a_landed_copy_once_its_first_call_is_behind_it() {
    let (place, page) = (on(TEXT, card(0)), on(PAGE, card(0)));
    for owed in [false, true] {
        let mut sketch = Sketch::new()
            .device(card(0), BUDGET)
            .footing(place, 8, [1.7, 150_000.0, 2.0])
            .footing(place, 32, [5.4, 377_000.0, 4.0])
            .footing(page, 8, [3.8, 20.0, 5.0])
            .backlog(TEXT, 40_000_000, 100.0);
        ready_after(&mut sketch, place, 0.0);
        ready_after(&mut sketch, page, 1.0);
        sketch.situation.loaded.extend([(place, 8), (page, 8)]);
        let marked = if owed { &mut sketch.situation.untried } else { &mut sketch.situation.unused };
        marked.insert(place);
        let larger = Standings::default().with(place, 32);
        assert_eq!((due(&sketch.situation, &larger), reckoned(&sketch.situation, &larger).loads), (Vec::new(), 1));
    }
}

#[test]
fn a_second_load_is_not_spared_where_the_work_would_end_a_little_later() {
    let mut both = Standings::default();
    let mut sketch = Sketch::new().backlog(TEXT, 100, 1.0);
    for place in [on(TEXT, card(0)), on(TEXT, card(1))] {
        sketch = sketch.device(place.device, BUDGET).footing(place, 8, [1.7, 1_000.0, 1.0]);
        both = both.with(place, 8);
    }
    assert_eq!(replanned(&sketch.situation, &both, 0.1).standings, both);
}

#[test]
fn a_second_load_is_not_spared_where_the_answer_to_a_search_would_come_a_little_later() {
    let (later, sooner) = (on(TEXT, card(0)), on(TEXT, card(1)));
    let (page, reading) = (on(PAGE, card(1)), on(READING, card(2)));
    let mut sketch = Sketch::new()
        .device(card(0), tenths(40))
        .device(card(1), tenths(40))
        .device(card(2), BUDGET)
        .footing(later, 8, [1.7, 150_000.0, 1.05])
        .footing(sooner, 8, [1.7, 150_000.0, 1.0])
        .footing(page, 8, [3.8, 20.0, 5.0])
        .footing(reading, 16, [10.1, 13.0, 8.0])
        .backlog(TEXT, 256, 1.0)
        .backlog(PAGE, FIVE_CALLS, 1.0)
        .backlog(READING, 130, 1.0)
        .sought(TEXT);
    ready_after(&mut sketch, page, 0.0);
    ready_after(&mut sketch, reading, 0.0);
    sketch.situation.loaded.extend([(page, 8), (reading, 16)]);
    sketch.situation.backlogs.entry(TEXT).and_modify(|backlog| backlog.searches = backlog.units);
    sketch.situation.wanted.clear();
    let held = Standings::of(&sketch.situation.loaded).with(sooner, 8);
    assert_eq!(reckoned(&sketch.situation, &held).loads, 2);
    assert_eq!(replanned(&sketch.situation, &held, 0.1).standings, held);
}

#[test]
fn the_last_call_of_a_model_at_work_is_left_to_it_though_its_card_is_wanted_by_other_work() {
    let (here, there, describing) = (on(PAGE, card(0)), on(PAGE, card(1)), on(DESCRIBING, card(0)));
    let mut sketch = Sketch::new()
        .device(card(0), BUDGET)
        .device(card(1), BUDGET)
        .footing(here, 8, [3.8, 20.0, 5.0])
        .footing(there, 8, [3.8, 20.0, 5.0])
        .footing(describing, 2, [11.1, 1.5, 10.0])
        .backlog(PAGE, ONE_CALL, 50.0)
        .backlog(DESCRIBING, 60, 50.0);
    ready_after(&mut sketch, here, 0.0);
    ready_after(&mut sketch, describing, 0.0);
    sketch.situation.loaded.extend([(here, 8), (describing, 2)]);
    for held in [Standings::of(&sketch.situation.loaded), Standings::default().with(describing, 2)] {
        assert_eq!(due(&sketch.situation, &replanned(&sketch.situation, &held, 0.0).standings), []);
    }
}

#[test]
fn the_model_kept_for_the_next_search_outstays_an_idle_one_that_no_plan_names() {
    let (kept, idle, page) = (on(TEXT, card(0)), on(RANKING, card(0)), on(PAGE, card(0)));
    let mut sketch = Sketch::new()
        .device(card(0), tenths(60))
        .footing(kept, 8, [2.0, 150_000.0, 2.0])
        .footing(idle, 10, [2.0, 30_000.0, 2.0])
        .footing(page, 8, [3.8, 20.0, 5.0])
        .backlog(PAGE, FIVE_CALLS, 50.0);
    ready_after(&mut sketch, kept, 0.0);
    ready_after(&mut sketch, idle, 0.0);
    sketch.situation.loaded.extend([(kept, 8), (idle, 10)]);
    sketch.situation.wanted.insert(TEXT);
    let asked = due(&sketch.situation, &planned(&sketch).standings);
    assert_eq!(asked, [Directive::Unload { hosting: idle }, Directive::Load { hosting: page, size: 8 }]);
}

fn offered_everywhere(world: &mut World, count: u32, makes: &[&Make]) {
    world.pace.tick = Duration::from_secs(10);
    world.pace.rows = makes.iter().map(|make| (make.model, make.row)).collect();
    for number in 0..count {
        for make in makes {
            let truths: Vec<Truth> = make.grades.iter().map(|grade| truth(*grade, card(number))).collect();
            let interest = if make.searched { Interest::Searched } else { Interest::Unsearched };
            offered(world, on(make.model, card(number)), interest, &truths);
        }
    }
}

fn free_cards(count: u32, seed: u64, wanted: fn(&Make) -> bool) -> World {
    let mut world = (0..count).fold(World::new(seed), |world, number| world.device(card(number), tenths(240)));
    let makes: Vec<&Make> = MAKES.iter().filter(|make| wanted(make)).collect();
    offered_everywhere(&mut world, count, &makes);
    world
}

#[test]
fn a_wave_that_one_call_carries_is_loaded_on_one_of_two_free_cards() {
    let mut world = free_cards(2, 1, |make| make.model == PAGE);
    world.work(PAGE, ONE_CALL, 10.0);
    world.run(Duration::from_secs(30));
    assert_eq!((world.told.loads.len(), world.told.done.get(&PAGE)), (1, Some(&ONE_CALL)));
}

fn loaded_again_unused(events: &[(Moment, Event)]) -> Vec<Hosting> {
    let mut unused: Vec<Hosting> = Vec::new();
    let mut again = Vec::new();
    for (_, event) in events {
        match event {
            Event::Load(hosting, _) if unused.contains(hosting) => again.push(*hosting),
            Event::Load(hosting, _) => unused.push(*hosting),
            Event::Began(hosting, _) => unused.retain(|other| other != hosting),
            Event::Refused(..) | Event::Unload(..) | Event::Changed | Event::Asked => {}
        }
    }
    again
}

fn waves_given(world: &mut World, seeded: &mut Seeded) -> u64 {
    let mut given = 0_u64;
    for _ in 0..WAVES {
        let least = seeded.below(100);
        for make in MAKES.iter().take(4) {
            let units = make.row.saturating_mul(seeded.below(100)).saturating_add(1);
            if units > least {
                world.work(make.model, units, 50.0);
                given = given.saturating_add(units);
            }
        }
        if seeded.below(2) > 0 {
            world.search(TEXT, Duration::from_secs(1));
        }
        world.run(Duration::from_secs(90));
    }
    given
}

#[test]
fn on_generated_equal_cards_no_copy_runs_nothing_no_work_is_lost_and_a_search_goes_first() {
    for seed in 0..MACHINES {
        let mut seeded = Seeded::new(seed);
        let count = u32::try_from(seeded.below(5)).unwrap_or(0).saturating_add(2);
        let mut world = free_cards(count, seed, |make| make.model != HUGE);
        world.pace.jitter = 40;
        let given = waves_given(&mut world, &mut seeded);
        let done: u64 = world.told.done.values().sum();
        let events = &world.told.events;
        assert_eq!((seed, copies_in_vain(events), loaded_again_unused(events)), (seed, Vec::new(), Vec::new()));
        assert_eq!((seed, done, &world.told.faults), (seed, given, &Vec::new()));
        assert!(world.asked.values().all(Vec::is_empty), "seed {seed}: a search waits");
    }
}
