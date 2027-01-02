use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::backlog::Backlog;
use sift_plan::hosting::{DeviceId, DevicePlace, Hosting, ModelGroup, ModelId};
use sift_plan::lodgings::Supply;
use sift_plan::planner::{Happening, Planner};
use sift_plan::prices::{Price, Prices};
use sift_plan::reckoning::Directive;
use sift_plan::shifts::{Shift, Stood, replanned};
use sift_plan::situation::Standings;

use crate::{GB, Sketch, TEXT, card, on};

const TOTAL: u64 = 10_000;
const PLACE: DeviceId = DeviceId { machine: 0, place: DevicePlace::Card(0) };
const FIRST: Hosting = Hosting { model: ModelId(1), device: PLACE };
const SECOND: Hosting = Hosting { model: ModelId(2), device: PLACE };
const GUESSED: Duration = Duration::from_millis(1);

fn planner_with_two_models() -> Planner {
    let mut planner = Planner::default();
    let now = Moment::at(0);
    planner.supply(now, Supply::Came { device: PLACE, total: TOTAL });
    planner.supply(now, Supply::Read { device: PLACE, free: TOTAL });
    for hosting in [FIRST, SECOND] {
        let price = Price { size: 1, bytes: 100, each: GUESSED.as_secs_f64(), built: true };
        let prices =
            Prices { group: ModelGroup(0), searched: true, sizes: vec![price], load: GUESSED, build: Duration::ZERO };
        planner.supply(now, Supply::Priced { hosting, prices });
    }
    planner
}

fn loads_asked(planner: &mut Planner, hosting: Hosting, now: Moment) -> Vec<Directive> {
    let backlog = Backlog { units: 1_000, searches: 0, worth: 1.0, head: 1.0, since: now };
    planner.hear(now, Happening::Waits { model: hosting.model, backlog });
    planner.direct(now).into_iter().map(|one| one.directive).collect()
}

fn asked_after_being_wrong_by(times: u32) -> Vec<Directive> {
    let mut planner = planner_with_two_models();
    let took = GUESSED.saturating_mul(times);
    loads_asked(&mut planner, FIRST, Moment::at(0));
    let now = Moment::at(0).after(took);
    planner.hear(now, Happening::Loaded { hosting: FIRST });
    planner.hear(now, Happening::Ran { hosting: FIRST, units: 1, took: Some(took) });
    loads_asked(&mut planner, SECOND, now)
}

#[test]
fn work_with_free_room_is_given_a_place_however_wrong_the_planner_was_before() {
    let load = Directive::Load { hosting: SECOND, size: 1 };
    for times in [10, 1_000, 100_000] {
        assert_eq!(asked_after_being_wrong_by(times), [load], "wrong by {times}");
    }
}

fn shifts_to_a_size_faster_by(units_a_second: f64) -> Vec<Shift> {
    let held = on(TEXT, card(0));
    let mut sketch = Sketch::new()
        .device(card(0), GB)
        .footing(held, 1, [0.5, 100.0, 0.0])
        .footing(held, 2, [0.5, units_a_second, 0.0])
        .backlog(TEXT, 1_000, 1.0);
    sketch.situation.loaded.insert(held, 1);
    replanned(&sketch.situation, &Standings::of(&sketch.situation.loaded), 0.1).shifts
}

#[test]
fn a_shift_that_gains_less_than_the_error_is_not_taken_and_one_that_gains_more_is() {
    assert_eq!(shifts_to_a_size_faster_by(105.0), []);
    let larger = Stood { hosting: on(TEXT, card(0)), size: 2 };
    assert_eq!(shifts_to_a_size_faster_by(120.0), [Shift::Stand(larger)]);
}
