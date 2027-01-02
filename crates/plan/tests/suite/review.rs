use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::backlog::Backlog;
use sift_plan::hosting::{DeviceId, DevicePlace, Hosting, ModelGroup, ModelId};
use sift_plan::hung::LoadNews;
use sift_plan::lodgings::Supply;
use sift_plan::planner::{Happening, Planner, Reason};
use sift_plan::prices::{Price, Prices};
use sift_plan::reckoning::{Directive, due};
use sift_plan::shifts::replanned;
use sift_plan::situation::Standings;
use sift_plan::stay::FIRST_STAY;

use crate::{GB, PAGE, Sketch, TEXT, card, on};

const TOTAL: u64 = 1_000;
const PLACE: DeviceId = DeviceId { machine: 0, place: DevicePlace::Card(0) };

const fn held(model: u32) -> Hosting {
    Hosting { model: ModelId(model), device: PLACE }
}

fn after(seconds: u64) -> Moment {
    Moment::at(0).after(Duration::from_secs(seconds))
}

fn listed(hosting: Hosting, sizes: &[(u32, f64)], bytes: u64) -> Supply {
    let price = |one: &(u32, f64)| Price { size: one.0, bytes, each: one.1, built: true };
    let prices = Prices {
        group: ModelGroup(0),
        searched: true,
        sizes: sizes.iter().map(price).collect(),
        load: Duration::from_millis(1),
        build: Duration::ZERO,
    };
    Supply::Priced { hosting, prices }
}

fn planner_with(models: u32, bytes: u64) -> Planner {
    let mut planner = Planner::default();
    let now = Moment::at(0);
    planner.supply(now, Supply::Came { device: PLACE, total: TOTAL });
    planner.supply(now, Supply::Read { device: PLACE, free: TOTAL });
    for model in 1..=models {
        planner.supply(now, listed(held(model), &[(1, 1e-3)], bytes));
    }
    planner
}

fn owing(planner: &mut Planner, model: u32, units: u64, now: Moment) {
    let backlog = Backlog { units, searches: 0, worth: 1.0, head: 1.0, since: now };
    planner.hear(now, Happening::Waits { model: ModelId(model), backlog });
}

fn asking(planner: &mut Planner, model: u32, calls: u64, now: Moment) {
    let backlog = Backlog { units: calls, searches: calls, worth: 1.0, head: 1.0, since: now };
    planner.hear(now, Happening::Waits { model: ModelId(model), backlog });
}

fn directed(planner: &mut Planner, now: Moment) -> Vec<Directive> {
    planner.direct(now).into_iter().map(|one| one.directive).collect()
}

fn standing_in(planner: &mut Planner, models: &[u32]) {
    let now = Moment::at(0);
    for model in models {
        owing(planner, *model, 1_000, now);
    }
    planner.direct(now);
    for model in models {
        planner.hear(now, Happening::Loaded { hosting: held(*model) });
    }
}

fn unloads(directives: &[Directive]) -> usize {
    directives.iter().filter(|one| matches!(one, Directive::Unload { .. })).count()
}

#[test]
fn work_that_fits_is_given_a_place_though_another_model_can_never_be_hosted_and_the_margin_is_large() {
    let sketch = Sketch::new()
        .device(card(0), GB)
        .footing(on(TEXT, card(0)), 1, [2.0, 100.0, 1.0])
        .footing(on(PAGE, card(0)), 1, [0.5, 100.0, 1.0])
        .backlog(TEXT, 100_000, 1.0)
        .backlog(PAGE, 10, 1.0);
    let planned = replanned(&sketch.situation, &Standings::default(), 5.0);
    assert_eq!(planned.standings, Standings::default().with(on(PAGE, card(0)), 1));
}

#[test]
fn of_two_equal_backlogs_that_do_not_fit_together_one_is_given_a_place_though_the_margin_is_one() {
    let sketch = Sketch::new()
        .device(card(0), GB)
        .footing(on(TEXT, card(0)), 1, [0.8, 100.0, 1.0])
        .footing(on(PAGE, card(0)), 1, [0.8, 100.0, 1.0])
        .backlog(TEXT, 100, 1.0)
        .backlog(PAGE, 100, 1.0);
    let planned = replanned(&sketch.situation, &Standings::default(), 1.0);
    let loads = due(&sketch.situation, &planned.standings);
    assert_eq!(loads.iter().filter(|one| matches!(one, Directive::Load { .. })).count(), 1);
    let again = replanned(&sketch.situation, &planned.standings, 1.0);
    assert_eq!((again.standings, again.shifts.len()), (planned.standings, 0));
}

#[test]
fn a_call_of_no_units_and_an_ended_call_leave_the_margin_as_it_was() {
    let mut planner = planner_with(0, 100);
    let now = Moment::at(0);
    planner.supply(now, listed(held(1), &[(1, 1e-3), (2, 0.00095)], 100));
    standing_in(&mut planner, &[1]);
    let loaded = planner.situation(now).loaded;
    for _ in 0..8 {
        planner.hear(now, Happening::Began { hosting: held(1) });
        planner.hear(now, Happening::Ran { hosting: held(1), units: 0, took: Some(Duration::from_secs(1)) });
        planner.hear(now, Happening::Began { hosting: held(1) });
        planner.hear(now, Happening::Over { hosting: held(1) });
    }
    assert_eq!(directed(&mut planner, now), []);
    assert_eq!(planner.situation(now).loaded, loaded);
}

fn wanted(planner: &Planner, now: Moment) -> bool {
    planner.situation(now).wanted.contains(&ModelId(1))
}

fn sought(planner: &mut Planner, stay: Duration, now: Moment) {
    planner.hear(now, Happening::Sought { model: ModelId(1), stay });
}

#[test]
fn a_sought_model_that_stands_nowhere_is_wanted_until_loaded_then_until_its_first_call_then_for_its_stay() {
    let mut planner = planner_with(1, 100);
    sought(&mut planner, Duration::from_secs(10), after(0));
    let long = after(1_000_000);
    assert!(wanted(&planner, long));
    assert_eq!(directed(&mut planner, long), [Directive::Load { hosting: held(1), size: 1 }]);
    planner.hear(long, Happening::Loaded { hosting: held(1) });
    let first = long.after(FIRST_STAY);
    assert!(wanted(&planner, long.after(FIRST_STAY.saturating_sub(Duration::from_nanos(1)))));
    assert!(!wanted(&planner, first));
    let served = long.after(Duration::from_secs(1));
    planner.hear(served, Happening::Began { hosting: held(1) });
    planner.hear(served, Happening::Over { hosting: held(1) });
    assert!(wanted(&planner, served.after(Duration::from_secs(9))));
    assert!(!wanted(&planner, served.after(Duration::from_secs(10))));
}

#[test]
fn a_sought_model_that_stands_is_wanted_for_its_stay_from_the_search() {
    let mut planner = planner_with(1, 100);
    standing_in(&mut planner, &[1]);
    sought(&mut planner, Duration::from_secs(10), after(5));
    assert!(wanted(&planner, after(14)));
    assert!(!wanted(&planner, after(15)));
}

#[test]
fn a_stay_of_zero_still_loads_a_model_that_stands_nowhere_and_a_wish_dropped_loads_nothing() {
    let mut planner = planner_with(1, 100);
    sought(&mut planner, Duration::ZERO, after(0));
    assert_eq!(directed(&mut planner, after(0)), [Directive::Load { hosting: held(1), size: 1 }]);
    let mut dropped = planner_with(1, 100);
    sought(&mut dropped, Duration::from_secs(10), after(0));
    dropped.hear(after(0), Happening::Unsought { model: ModelId(1) });
    assert_eq!(directed(&mut dropped, after(0)), []);
}

fn three_in_and_short() -> Planner {
    let mut planner = planner_with(3, 100);
    let now = Moment::at(0);
    standing_in(&mut planner, &[1, 2, 3]);
    planner.hear(now, Happening::Works { busy: true });
    for model in 1..=3 {
        owing(&mut planner, model, 1_000, now);
    }
    planner.supply(after(60), Supply::Read { device: PLACE, free: 0 });
    planner
}

#[test]
fn one_shortage_unloads_only_what_covers_it_however_often_the_plan_runs_before_the_next_reading() {
    let mut planner = three_in_and_short();
    assert_eq!(unloads(&directed(&mut planner, after(60))), 1);
    assert_eq!(unloads(&directed(&mut planner, after(60))), 0);
    planner.supply(after(61), Supply::Read { device: PLACE, free: 0 });
    assert_eq!(unloads(&directed(&mut planner, after(61))), 0);
}

#[test]
fn a_reading_taken_while_a_model_loads_does_not_lower_the_budget() {
    let mut planner = planner_with(2, 400);
    let now = Moment::at(0);
    owing(&mut planner, 1, 1_000, now);
    assert_eq!(directed(&mut planner, now), [Directive::Load { hosting: held(1), size: 1 }]);
    planner.supply(after(1), Supply::Read { device: PLACE, free: TOTAL - 400 });
    planner.hear(after(1), Happening::Loaded { hosting: held(1) });
    owing(&mut planner, 2, 1_000, after(1));
    assert_eq!(directed(&mut planner, after(1)), []);
    planner.supply(after(2), Supply::Read { device: PLACE, free: TOTAL - 400 });
    assert_eq!(directed(&mut planner, after(2)), [Directive::Load { hosting: held(2), size: 1 }]);
}

#[test]
fn a_hosting_with_a_call_in_hand_drains_and_is_unloaded_once_the_call_is_over() {
    let mut planner = planner_with(2, 600);
    standing_in(&mut planner, &[1]);
    let now = after(1);
    planner.supply(now, Supply::Read { device: PLACE, free: TOTAL - 600 });
    planner.hear(now, Happening::Began { hosting: held(1) });
    owing(&mut planner, 1, 0, now);
    sought_other(&mut planner, now);
    assert_eq!(directed(&mut planner, now), []);
    assert_eq!(planner.draining().iter().copied().collect::<Vec<_>>(), [held(1)]);
    planner.hear(now, Happening::Over { hosting: held(1) });
    assert_eq!(directed(&mut planner, now).first(), Some(&Directive::Unload { hosting: held(1) }));
}

#[test]
fn a_sought_model_with_a_call_waiting_takes_the_card_from_a_sought_one_that_has_none() {
    let mut planner = planner_with(2, 600);
    let now = Moment::at(0);
    for model in [1, 2] {
        planner.hear(now, Happening::Sought { model: ModelId(model), stay: FIRST_STAY });
    }
    assert_eq!(directed(&mut planner, now), [Directive::Load { hosting: held(1), size: 1 }]);
    planner.hear(now, Happening::Loaded { hosting: held(1) });
    planner.supply(after(1), Supply::Read { device: PLACE, free: TOTAL - 600 });
    assert_eq!(directed(&mut planner, after(1)), []);
    asking(&mut planner, 2, 1, after(1));
    assert_eq!(directed(&mut planner, after(1)), [Directive::Unload { hosting: held(1) }]);
    planner.hear(after(1), Happening::Unloaded { hosting: held(1) });
    planner.supply(after(2), Supply::Read { device: PLACE, free: TOTAL });
    assert_eq!(directed(&mut planner, after(2)), [Directive::Load { hosting: held(2), size: 1 }]);
    planner.hear(after(2), Happening::Loaded { hosting: held(2) });
    planner.supply(after(3), Supply::Read { device: PLACE, free: TOTAL - 600 });
    asking(&mut planner, 1, 1, after(3));
    assert_eq!(directed(&mut planner, after(3)), []);
    asking(&mut planner, 2, 0, after(3));
    assert_eq!(directed(&mut planner, after(3)), [Directive::Unload { hosting: held(2) }]);
}

fn sought_other(planner: &mut Planner, now: Moment) {
    planner.hear(now, Happening::Sought { model: ModelId(2), stay: FIRST_STAY });
}

#[test]
fn a_load_that_cannot_be_granted_does_not_hold_back_an_unload() {
    let mut planner = planner_with(2, 600);
    standing_in(&mut planner, &[1]);
    owing(&mut planner, 1, 0, after(60));
    planner.supply(after(60), Supply::Read { device: PLACE, free: 0 });
    sought_other(&mut planner, after(60));
    let told = planner.direct(after(60));
    let short: Vec<_> = told.iter().map(|one| (one.directive, matches!(one.reason, Reason::Short { .. }))).collect();
    assert_eq!(unloads(&told.iter().map(|one| one.directive).collect::<Vec<_>>()), 1, "{short:?}");
}

#[test]
fn a_hosting_that_is_out_and_can_no_longer_be_priced_is_forgotten_and_one_that_is_in_is_kept() {
    let mut planner = planner_with(2, 100);
    standing_in(&mut planner, &[1]);
    let now = after(1);
    planner.supply(now, Supply::Unpriced { hosting: held(1) });
    planner.supply(now, Supply::Unpriced { hosting: held(2) });
    let kept: Vec<Hosting> = planner.situation(now).footings.keys().copied().collect();
    assert_eq!(kept, [held(1)]);
}

#[test]
fn a_second_search_while_the_model_loads_keeps_the_wish_until_the_first_call() {
    let mut planner = planner_with(1, 100);
    let stay = Duration::from_secs(10);
    sought(&mut planner, stay, after(0));
    directed(&mut planner, after(0));
    sought(&mut planner, stay, after(1));
    planner.hear(after(2), Happening::Loaded { hosting: held(1) });
    assert!(wanted(&planner, after(30)));
}

#[test]
fn the_wish_of_a_loaded_sought_model_ends_with_the_first_call_that_served_units() {
    let mut planner = planner_with(1, 100);
    let stay = Duration::from_secs(10);
    sought(&mut planner, stay, after(0));
    directed(&mut planner, after(0));
    planner.hear(after(0), Happening::Loaded { hosting: held(1) });
    planner.hear(after(1), Happening::Began { hosting: held(1) });
    planner.hear(after(1), Happening::Ran { hosting: held(1), units: 0, took: Some(Duration::from_secs(1)) });
    assert!(wanted(&planner, after(30)));
    planner.hear(after(30), Happening::Began { hosting: held(1) });
    planner.hear(after(30), Happening::Ran { hosting: held(1), units: 1, took: Some(Duration::from_secs(1)) });
    assert!(wanted(&planner, after(39)));
    assert!(!wanted(&planner, after(40)));
}

#[test]
fn a_shortage_that_the_draining_hosting_covers_unloads_nothing_beside_it() {
    let mut planner = Planner::default();
    let now = Moment::at(0);
    planner.supply(now, Supply::Came { device: PLACE, total: TOTAL });
    planner.supply(now, Supply::Read { device: PLACE, free: TOTAL });
    planner.supply(now, listed(held(1), &[(1, 1e-3)], 600));
    planner.supply(now, listed(held(2), &[(1, 1e-3)], 100));
    planner.supply(now, listed(held(3), &[(1, 1e-3)], 500));
    standing_in(&mut planner, &[1, 2]);
    planner.hear(now, Happening::Works { busy: true });
    owing(&mut planner, 1, 0, after(1));
    planner.hear(after(1), Happening::Began { hosting: held(1) });
    planner.hear(after(1), Happening::Sought { model: ModelId(3), stay: FIRST_STAY });
    planner.supply(after(1), Supply::Read { device: PLACE, free: 40 });
    assert_eq!(unloads(&directed(&mut planner, after(1))), 0);
    assert_eq!(planner.draining().iter().copied().collect::<Vec<_>>(), [held(1)]);
}

#[test]
fn a_copy_is_unused_from_its_landing_until_a_call_has_served_units() {
    let mut planner = planner_with(1, 100);
    let (now, hosting) = (Moment::at(0), held(1));
    let mut unused = Vec::new();
    owing(&mut planner, 1, 1_000, now);
    planner.direct(now);
    let steps = [
        Happening::Load { hosting, news: LoadNews::Began },
        Happening::Loaded { hosting },
        Happening::Ran { hosting, units: 0, took: Some(Duration::from_secs(1)) },
        Happening::Unloaded { hosting },
    ];
    for step in steps {
        planner.hear(now, step);
        unused.push(planner.situation(now).unused.contains(&hosting));
    }
    planner.direct(now);
    for step in
        [Happening::Loaded { hosting }, Happening::Ran { hosting, units: 8, took: Some(Duration::from_secs(1)) }]
    {
        planner.hear(now, step);
        unused.push(planner.situation(now).unused.contains(&hosting));
    }
    assert_eq!(unused, [false, true, true, false, true, false]);
}
