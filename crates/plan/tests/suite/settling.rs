use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::backlog::Backlog;
use sift_plan::hosting::{DeviceId, DevicePlace, Hosting, ModelGroup};
use sift_plan::lodgings::Supply;
use sift_plan::planner::{Happening, Planner};
use sift_plan::prices::{Price, Prices};
use sift_plan::reckoning::Directive;

use crate::{PAGE, TEXT, card, on};

const PROCESSOR: DeviceId = DeviceId { machine: 0, place: DevicePlace::Processor };
const TOTAL: u64 = 10_000;
const EACH: u64 = 4_000;
const THERE: Hosting = on(TEXT, card(0));
const ELSEWHERE: Hosting = on(TEXT, PROCESSOR);
const BESIDE: Hosting = on(PAGE, card(0));

fn after(seconds: u64) -> Moment {
    Moment::at(0).after(Duration::from_secs(seconds))
}

fn priced(planner: &mut Planner, hosting: Hosting, bytes: u64) {
    let price = Price { size: 1, bytes, each: 1e-3, built: true };
    let load = Duration::from_secs(1);
    let group = ModelGroup(hosting.model.0);
    let prices = Prices { group, searched: false, sizes: vec![price], load, build: Duration::ZERO };
    planner.supply(after(0), Supply::Priced { hosting, prices });
}

fn owes(planner: &mut Planner, hosting: Hosting, units: u64, now: Moment) {
    let backlog = Backlog { units, searches: 0, worth: 1.0, head: 1.0, since: now };
    planner.hear(now, Happening::Waits { model: hosting.model, backlog });
}

fn reads(planner: &mut Planner, free: u64, now: Moment) {
    planner.supply(now, Supply::Read { device: card(0), free });
}

fn directed(planner: &mut Planner, now: Moment) -> Vec<Directive> {
    planner.direct(now).into_iter().map(|one| one.directive).collect()
}

const fn load(hosting: Hosting) -> Directive {
    Directive::Load { hosting, size: 1 }
}

fn both_on_the_card() -> Planner {
    let mut planner = Planner::default();
    for device in [card(0), PROCESSOR] {
        planner.supply(after(0), Supply::Came { device, total: TOTAL });
        planner.supply(after(0), Supply::Read { device, free: TOTAL });
    }
    priced(&mut planner, THERE, EACH);
    priced(&mut planner, BESIDE, EACH);
    priced(&mut planner, ELSEWHERE, EACH);
    for hosting in [THERE, BESIDE] {
        owes(&mut planner, hosting, 1_000, after(1));
    }
    assert_eq!(directed(&mut planner, after(1)), [load(THERE), load(BESIDE)]);
    for hosting in [THERE, BESIDE] {
        planner.hear(after(2), Happening::Loaded { hosting });
        planner.hear(after(2), Happening::Ran { hosting, units: 1_000, took: Some(Duration::from_secs(1)) });
    }
    owes(&mut planner, THERE, 0, after(2));
    planner
}

fn neighbour_leaves(planner: &mut Planner, now: Moment) {
    owes(planner, BESIDE, 0, now);
    assert!(planner.release(BESIDE, now), "the neighbour lay there");
}

fn put_out_as_short() -> Planner {
    let mut planner = both_on_the_card();
    reads(&mut planner, 500, after(3));
    assert_eq!(directed(&mut planner, after(3)), [Directive::Unload { hosting: THERE }]);
    planner
}

fn assert_loaded_once_the_card_has_settled(planner: &mut Planner) {
    assert_eq!(directed(planner, after(7)), [], "the card is in motion, which is no reason for the processor");
    planner.hear(after(8), Happening::Unloaded { hosting: BESIDE });
    reads(planner, 8_500, after(9));
    assert_eq!(directed(planner, after(9)), [load(THERE)]);
}

#[test]
fn a_model_put_out_as_short_while_another_leaves_its_card_waits_for_the_card_to_settle() {
    let mut planner = put_out_as_short();
    neighbour_leaves(&mut planner, after(4));
    planner.hear(after(5), Happening::Unloaded { hosting: THERE });
    owes(&mut planner, THERE, 1_000, after(6));
    assert_loaded_once_the_card_has_settled(&mut planner);
}

#[test]
fn a_model_that_was_offered_more_than_its_card_shows_while_another_leaves_waits_for_the_card_to_settle() {
    let mut planner = put_out_as_short();
    planner.hear(after(4), Happening::Unloaded { hosting: THERE });
    reads(&mut planner, 4_500, after(5));
    assert_eq!(directed(&mut planner, after(5)), []);
    neighbour_leaves(&mut planner, after(6));
    reads(&mut planner, 4_400, after(6));
    owes(&mut planner, THERE, 1_000, after(6));
    assert_loaded_once_the_card_has_settled(&mut planner);
}

#[test]
fn a_model_too_large_for_what_its_card_can_give_goes_to_the_processor_also_while_the_card_is_in_motion() {
    let mut planner = both_on_the_card();
    reads(&mut planner, 2_000, after(3));
    planner.hear(after(3), Happening::Unloaded { hosting: THERE });
    priced(&mut planner, THERE, TOTAL);
    neighbour_leaves(&mut planner, after(4));
    reads(&mut planner, 6_000, after(4));
    owes(&mut planner, THERE, 1_000, after(4));
    assert_eq!(directed(&mut planner, after(4)), [load(ELSEWHERE)]);
}

#[test]
fn a_model_whose_card_is_not_read_any_more_goes_to_the_processor() {
    let mut planner = put_out_as_short();
    planner.hear(after(4), Happening::Unloaded { hosting: THERE });
    planner.supply(after(5), Supply::Unread { device: card(0) });
    owes(&mut planner, THERE, 1_000, after(5));
    assert_eq!(directed(&mut planner, after(5)), [load(ELSEWHERE)]);
}
