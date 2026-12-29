use sift_core::time::Moment;
use sift_plan::hosting::{DeviceId, DevicePlace};
use sift_plan::ledger::MOST_DEVICES;
use sift_plan::lodgings::Supply;
use sift_plan::planner::Planner;
use sift_plan::reckoning::Directive;

use crate::weighing::{PLACE, TOLD, TOTAL, after, directed, held, landed, offered_by, owes, priced, reads, weights};
use crate::world::UNREAD;

fn resized(planner: &mut Planner, total: u64, now: Moment) {
    planner.supply(now, Supply::Came { device: PLACE, total });
}

fn budget(planner: &Planner, now: Moment) -> Option<u64> {
    planner.situation(now).budgets.get(&PLACE).copied()
}

#[test]
fn a_model_stays_as_it_was_priced_when_its_device_is_read_with_another_total() {
    let mut planner = offered_by(UNREAD, &[TOLD, 300]);
    landed(&mut planner, &[1], after(1));
    resized(&mut planner, TOTAL, after(2));
    reads(&mut planner, TOTAL / 2, after(2));
    assert_eq!(directed(&mut planner, after(2)), []);
    let loaded: Vec<_> = planner.situation(after(2)).loaded.into_keys().collect();
    assert_eq!((loaded, weights(&planner)), (vec![held(1)], vec![TOLD, 300]));
    assert_eq!(budget(&planner, after(2)), Some(TOTAL / 2 + TOLD - TOTAL / 10));
    owes(&mut planner, 2, 1_000, after(2));
    assert_eq!(directed(&mut planner, after(2)), [Directive::Load { hosting: held(2), size: 1 }]);
}

#[test]
fn what_was_read_free_under_another_total_no_longer_counts() {
    let mut planner = priced(&[TOLD]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, TOTAL / 2, after(2));
    planner.direct(after(2));
    resized(&mut planner, 2 * TOTAL, after(3));
    assert_eq!(budget(&planner, after(3)), Some(0));
    reads(&mut planner, 2 * TOTAL, after(3));
    assert_eq!(budget(&planner, after(3)), Some(2 * TOTAL - TOTAL / 5));
}

#[test]
fn a_device_told_again_with_the_same_total_changes_nothing() {
    let mut planner = priced(&[TOLD]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, TOTAL / 2, after(2));
    let before = planner.clone();
    resized(&mut planner, TOTAL, after(3));
    assert_eq!(planner, before);
}

#[test]
fn a_planner_that_holds_as_many_devices_as_it_can_still_takes_another_total_of_one() {
    let mut planner = priced(&[TOLD]);
    for number in 1..=u32::try_from(MOST_DEVICES).unwrap_or(0) {
        let device = DeviceId { machine: 0, place: DevicePlace::Card(number) };
        planner.supply(after(0), Supply::Came { device, total: TOTAL });
    }
    resized(&mut planner, 2 * TOTAL, after(1));
    reads(&mut planner, 2 * TOTAL, after(1));
    let budgets = planner.situation(after(1)).budgets;
    assert_eq!((budgets.len(), budgets.get(&PLACE)), (MOST_DEVICES, Some(&(2 * TOTAL - TOTAL / 5))));
}
