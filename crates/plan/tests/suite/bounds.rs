use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::backlog::Backlog;
use sift_plan::hosting::{DeviceId, DevicePlace, Hosting, MOST_HOSTED, MOST_PRICES, ModelGroup, ModelId};
use sift_plan::ledger::{DeviceLedger, MOST_READINGS};
use sift_plan::lodgings::{MOST_DEVICES, Supply};
use sift_plan::planner::{Happening, Planner, Reason};
use sift_plan::prices::{Price, Prices, Quarters};
use sift_plan::reckoning::Directive;
use sift_plan::sizes::{CallSizes, MOST_CALL_SIZES};
use sift_plan::stay::{MOST_GAPS, SearchGaps};

const TOTAL: u64 = 10_000;

fn numbered(number: usize) -> u32 {
    u32::try_from(number).unwrap_or(0)
}

const fn placed(number: u32) -> DeviceId {
    DeviceId { machine: 0, place: DevicePlace::Card(number) }
}

fn priced_with(sizes: u32) -> Prices {
    let price = |size| Price { size, bytes: 100, each: 1e-3, built: true };
    Prices {
        group: ModelGroup(0),
        searched: true,
        sizes: (1..=sizes).map(price).collect(),
        load: Duration::from_millis(1),
        build: Duration::ZERO,
    }
}

#[test]
fn a_planner_keeps_no_more_devices_than_its_bound() {
    let mut planner = Planner::default();
    for number in 0..=numbered(MOST_DEVICES) {
        planner.supply(Moment::at(0), Supply::Came { device: placed(number), total: TOTAL });
    }
    assert_eq!(planner.situation(Moment::at(0)).budgets.len(), MOST_DEVICES);
}

#[test]
fn a_planner_keeps_no_more_hostings_than_its_bound() {
    let mut planner = Planner::default();
    for number in 0..=numbered(MOST_HOSTED) {
        let hosting = Hosting { model: ModelId(number), device: placed(0) };
        planner.supply(Moment::at(0), Supply::Priced { hosting, prices: priced_with(1) });
    }
    assert_eq!(planner.situation(Moment::at(0)).footings.len(), MOST_HOSTED);
}

#[test]
fn a_hosting_keeps_no_more_prices_than_their_bound() {
    let past = Quarters::priced(priced_with(numbered(MOST_PRICES).saturating_add(1)));
    let sizes: Vec<u32> = past.footings(Moment::at(0)).iter().map(|footing| footing.size).collect();
    assert_eq!(sizes, (1..=numbered(MOST_PRICES)).collect::<Vec<_>>());
}

#[test]
fn a_ledger_that_is_full_of_readings_lets_the_newest_but_one_go() {
    let mut ledger = DeviceLedger::new(TOTAL);
    let at = |second: u64| Moment::at(0).after(Duration::from_secs(second));
    let readings = u64::try_from(MOST_READINGS).unwrap_or(0).saturating_add(1);
    for second in 1..=readings {
        ledger.read(ledger.tenth().saturating_add(second), at(second));
    }
    let now = at(readings);
    let spans = [1, 2].map(|span| ledger.budget(now, Duration::from_secs(span)));
    assert_eq!(spans, [readings, readings.saturating_sub(2)]);
}

fn searched(first: u64, rest: usize) -> SearchGaps {
    let mut gaps = SearchGaps::default();
    let mut at = Moment::at(0).after(Duration::from_secs(first));
    gaps.mark(at);
    for _ in 0..rest {
        at = at.after(Duration::from_secs(3));
        gaps.mark(at);
    }
    gaps
}

#[test]
fn a_home_forgets_the_oldest_gap_between_searches_past_the_bound() {
    let mut longer = SearchGaps::default();
    longer.mark(Moment::at(0));
    let mut at = Moment::at(0).after(Duration::from_secs(500));
    longer.mark(at);
    for _ in 0..MOST_GAPS {
        at = at.after(Duration::from_secs(3));
        longer.mark(at);
    }
    assert_eq!(longer, searched(500, MOST_GAPS));
}

#[test]
fn a_ladder_past_the_bound_keeps_its_smallest_sizes() {
    let most = u64::try_from(MOST_CALL_SIZES).unwrap_or(0);
    let kept = CallSizes::new((1..=most).collect());
    assert_eq!(CallSizes::new((1..=most.saturating_add(1)).collect()), kept);
}

fn waiting(planner: &mut Planner, model: ModelId, units: u64, now: Moment) {
    let backlog = Backlog { units, searches: 0, worth: 1.0, head: 1.0, since: now };
    planner.hear(now, Happening::Waits { model, backlog });
}

fn loading_once(planner: &mut Planner, hosting: Hosting, now: Moment) -> Vec<Directive> {
    waiting(planner, hosting.model, 1_000, now);
    let asked: Vec<Directive> = planner.direct(now).into_iter().map(|one| one.directive).collect();
    planner.hear(now, Happening::Loaded { hosting });
    asked
}

fn supplied() -> (Planner, Hosting) {
    let mut planner = Planner::default();
    let hosting = Hosting { model: ModelId(1), device: placed(0) };
    let now = Moment::at(0);
    planner.supply(now, Supply::Came { device: placed(0), total: TOTAL });
    planner.supply(now, Supply::Read { device: placed(0), free: TOTAL });
    planner.supply(now, Supply::Priced { hosting, prices: priced_with(1) });
    (planner, hosting)
}

#[test]
fn a_hosting_that_left_with_a_call_begun_can_be_told_to_leave_again() {
    let (mut planner, hosting) = supplied();
    let now = Moment::at(0);
    let load = Directive::Load { hosting, size: 1 };
    assert_eq!(loading_once(&mut planner, hosting, now), [load]);
    planner.hear(now, Happening::Began { hosting });
    planner.hear(now, Happening::Unloaded { hosting });
    assert_eq!(loading_once(&mut planner, hosting, now), [load]);
    waiting(&mut planner, hosting.model, 0, now);
    let told: Vec<_> = planner.direct(now).into_iter().map(|one| (one.directive, one.reason)).collect();
    assert_eq!(told, [(Directive::Unload { hosting }, Reason::Rest)]);
}

#[test]
fn work_for_a_model_that_has_no_quarters_plans_nothing() {
    let (mut planner, _) = supplied();
    let now = Moment::at(0);
    waiting(&mut planner, ModelId(999), 1_000, now);
    assert_eq!(planner.direct(now), []);
}
