use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::backlog::Backlog;
use sift_plan::hosting::{DeviceId, DevicePlace, Hosting, ModelGroup, ModelId};
use sift_plan::lodgings::Supply;
use sift_plan::planner::{Happening, Planner};
use sift_plan::prices::{Price, Prices};

const TOTAL: u64 = 10_000;
const PLACE: DeviceId = DeviceId { machine: 0, place: DevicePlace::Card(0) };
pub(crate) const HOSTING: Hosting = Hosting { model: ModelId(1), device: PLACE };
pub(crate) const LOADED_IN: Duration = Duration::from_secs(5);

pub(crate) fn listed(sizes: &[u32], each: f64, load: Duration) -> Supply {
    let price = |size: &u32| Price { size: *size, bytes: 100, each, built: true };
    let prices = Prices {
        group: ModelGroup(0),
        searched: true,
        sizes: sizes.iter().map(price).collect(),
        load,
        build: Duration::ZERO,
    };
    Supply::Priced { hosting: HOSTING, prices }
}

pub(crate) fn unprepared(build: Duration) -> Supply {
    let sizes = vec![Price { size: 1, bytes: 100, each: 1e-3, built: false }];
    let prices = Prices { group: ModelGroup(0), searched: true, sizes, load: LOADED_IN, build };
    Supply::Priced { hosting: HOSTING, prices }
}

pub(crate) fn place(planner: &mut Planner) {
    planner.supply(Moment::at(0), Supply::Came { device: PLACE, total: TOTAL });
    planner.supply(Moment::at(0), Supply::Read { device: PLACE, free: TOTAL });
}

pub(crate) fn priced() -> Planner {
    let mut planner = Planner::default();
    let now = Moment::at(0);
    place(&mut planner);
    planner.supply(now, listed(&[1, 2], 1e-3, Duration::from_millis(1)));
    planner
}

pub(crate) fn told_to_load(planner: &mut Planner, now: Moment) -> u32 {
    let backlog = Backlog { units: 1_000, searches: 0, worth: 1.0, head: 1.0, since: now };
    planner.hear(now, Happening::Waits { model: HOSTING.model, backlog });
    planner.direct(now);
    planner.situation(now).loaded.get(&HOSTING).copied().unwrap_or(0)
}

fn footed(planner: &Planner, now: Moment) -> Vec<(u32, f64, Duration)> {
    let situation = planner.situation(now);
    let footings = situation.footings.get(&HOSTING).into_iter().flatten();
    footings.map(|one| (one.size, one.each, one.ready)).collect()
}

fn run_and_left() -> (Planner, u32) {
    let mut planner = priced();
    let size = told_to_load(&mut planner, Moment::at(0));
    let now = Moment::at(0).after(LOADED_IN);
    planner.hear(now, Happening::Loaded { hosting: HOSTING });
    planner.hear(now, Happening::Ran { hosting: HOSTING, units: 4, took: Some(Duration::from_secs(2)) });
    planner.hear(now, Happening::Unloaded { hosting: HOSTING });
    (planner, size)
}

#[test]
fn a_model_priced_anew_keeps_what_was_measured_and_takes_guesses_for_new_sizes_only() {
    let (mut planner, ran) = run_and_left();
    let now = Moment::at(0).after(LOADED_IN);
    let kept = if ran == 1 { 2 } else { 1 };
    planner.supply(now, listed(&[ran, 7], 0.25, Duration::from_hours(1)));
    let sizes = footed(&planner, now);
    assert_eq!(sizes, [(ran, 0.5, LOADED_IN), (7, 0.25, LOADED_IN)]);
    assert!(!sizes.iter().any(|one| one.0 == kept));
}

#[test]
fn a_hosting_that_is_loading_or_in_ignores_a_new_price_list() {
    let mut planner = priced();
    let now = Moment::at(0);
    let size = told_to_load(&mut planner, now);
    let loading = footed(&planner, now);
    planner.supply(now, listed(&[7], 0.25, Duration::from_hours(1)));
    assert_eq!(footed(&planner, now), loading);
    planner.hear(now, Happening::Loaded { hosting: HOSTING });
    let held = footed(&planner, now);
    planner.supply(now, listed(&[7], 0.25, Duration::from_hours(1)));
    assert_eq!(footed(&planner, now), held);
    assert_eq!(planner.situation(now).loaded.get(&HOSTING), Some(&size));
}

#[test]
fn only_a_hosting_that_is_in_can_be_released_and_it_is_then_leaving() {
    let mut planner = priced();
    let now = Moment::at(0);
    assert!(!planner.release(HOSTING, now));
    let size = told_to_load(&mut planner, now);
    assert!(!planner.release(HOSTING, now));
    planner.hear(now, Happening::Loaded { hosting: HOSTING });
    assert_eq!(planner.situation(now).loaded.get(&HOSTING), Some(&size));
    assert!(planner.release(HOSTING, now));
    assert_eq!(planner.situation(now).loaded.get(&HOSTING), None);
    assert!(!planner.release(HOSTING, now));
}
