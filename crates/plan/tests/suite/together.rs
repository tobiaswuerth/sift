use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::hosting::{DeviceId, Hosting, ModelGroup, ModelId};
use sift_plan::hung::LoadNews;
use sift_plan::lodgings::Supply;
use sift_plan::planner::{Happening, Planner};
use sift_plan::prices::{Price, Prices};
use sift_plan::reckoning::Directive;

use crate::refusals::{
    LOAD_FIRST, LOAD_SECOND, SMALL, crowded, offered, refused_beside_a_small_one, refused_where_no_memory_is_read,
};
use crate::weighing::{LOAD, PLACE, TOLD, TOTAL, after, directed, gone, held, landed, offered_by, owes, reads};
use crate::world::UNREAD;

fn refused_then_landed_alone_and_offered_again() -> Planner {
    let mut planner = refused_where_no_memory_is_read();
    planner.direct(after(4));
    planner.hear(after(5), Happening::Unloaded { hosting: held(1) });
    assert_eq!(directed(&mut planner, after(5)), [LOAD_SECOND]);
    planner.hear(after(6), Happening::Loaded { hosting: held(2) });
    reads(&mut planner, UNREAD, after(6));
    owes(&mut planner, 2, 0, after(7));
    gone(&mut planner, 2, after(7));
    landed(&mut planner, &[1], after(8));
    reads(&mut planner, UNREAD, after(9));
    owes(&mut planner, 2, 10_000, after(9));
    planner
}

#[test]
fn a_model_refused_beside_another_is_not_loaded_beside_it_again_though_it_landed_alone_meanwhile() {
    let mut planner = refused_then_landed_alone_and_offered_again();
    assert_eq!(directed(&mut planner, after(9)), []);
    owes(&mut planner, 1, 0, after(10));
    assert_eq!(directed(&mut planner, after(10)), [Directive::Unload { hosting: held(1) }]);
    assert_eq!(directed(&mut planner, after(10)), []);
    planner.hear(after(11), Happening::Unloaded { hosting: held(1) });
    assert_eq!(directed(&mut planner, after(11)), [LOAD_SECOND]);
}

#[test]
fn what_did_not_fit_together_is_forgotten_once_memory_is_read_or_a_model_named_anew_and_not_as_a_process_ends() {
    let forgotten_after = |told: &[Supply]| {
        let mut planner = refused_then_landed_alone_and_offered_again();
        for one in told {
            planner.supply(after(9), one.clone());
        }
        directed(&mut planner, after(9)) == [LOAD_SECOND]
    };
    let other = DeviceId { machine: 1, ..PLACE };
    let resized = [Supply::Came { device: PLACE, total: TOTAL }, Supply::Read { device: PLACE, free: TOTAL }];
    let shown = [Supply::Read { device: PLACE, free: UNREAD - SMALL }];
    let named = [Supply::Anew { hosting: held(1) }];
    let named_elsewhere = [Supply::Anew { hosting: Hosting { device: other, ..held(1) } }];
    let ended = [Supply::Moved { device: PLACE }];
    let told: [&[Supply]; 5] = [&resized, &shown, &named, &named_elsewhere, &ended];
    assert_eq!(told.map(forgotten_after), [true, true, true, false, false]);
}

#[test]
fn an_idle_neighbour_of_a_refused_model_stays_until_a_reading_follows_the_refusal() {
    let mut planner = offered_by(UNREAD, &[SMALL, 300]);
    landed(&mut planner, &[1], after(1));
    owes(&mut planner, 1, 0, after(1));
    owes(&mut planner, 2, 10_000, after(1));
    assert_eq!(directed(&mut planner, after(1)), [LOAD_SECOND]);
    crowded(&mut planner, 2, after(2));
    assert_eq!(directed(&mut planner, after(2)), []);
    for second in [3, 4] {
        reads(&mut planner, UNREAD, after(second));
    }
    assert_eq!(directed(&mut planner, after(4)), [Directive::Unload { hosting: held(1) }]);
}

#[test]
fn a_model_larger_than_what_did_not_fit_together_loads_alone_and_its_landing_ends_the_note() {
    let mut planner = offered_by(UNREAD, &[SMALL, 300, 500]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, UNREAD, after(2));
    owes(&mut planner, 2, 10_000, after(2));
    assert_eq!(directed(&mut planner, after(2)), [LOAD_SECOND]);
    crowded(&mut planner, 2, after(3));
    owes(&mut planner, 1, 0, after(3));
    owes(&mut planner, 2, 0, after(3));
    owes(&mut planner, 3, 1_000, after(4));
    let third = Directive::Load { hosting: held(3), size: 1 };
    assert_eq!(directed(&mut planner, after(4)), [Directive::Unload { hosting: held(1) }]);
    planner.hear(after(5), Happening::Unloaded { hosting: held(1) });
    assert_eq!(directed(&mut planner, after(5)), [third]);
    owes(&mut planner, 1, 1_000, after(6));
    assert_eq!(directed(&mut planner, after(6)), []);
    planner.hear(after(7), Happening::Loaded { hosting: held(3) });
    assert_eq!(directed(&mut planner, after(7)), [LOAD_FIRST]);
}

fn one_lies_on_another_device(planner: &mut Planner, now: Moment) {
    let elsewhere = Hosting { model: ModelId(9), device: DeviceId { machine: 1, ..PLACE } };
    planner.supply(now, Supply::Came { device: elsewhere.device, total: TOTAL });
    planner.supply(now, Supply::Read { device: elsewhere.device, free: TOTAL });
    let price = Price { size: 1, bytes: TOLD, each: 1e-3, built: true };
    let prices =
        Prices { group: ModelGroup(9), searched: false, sizes: vec![price], load: LOAD, build: Duration::ZERO };
    planner.supply(now, Supply::Priced { hosting: elsewhere, prices });
    owes(planner, 9, 1_000, now);
    assert_eq!(directed(planner, now), [Directive::Load { hosting: elsewhere, size: 1 }]);
    planner.hear(now, Happening::Loaded { hosting: elsewhere });
}

#[test]
fn of_several_sums_that_did_not_fit_the_least_counts_and_one_just_below_it_that_landed_leaves_it() {
    let mut planner = offered_by(UNREAD, &[SMALL, 300, 299, 500, 200]);
    landed(&mut planner, &[1], after(1));
    reads(&mut planner, UNREAD, after(2));
    one_lies_on_another_device(&mut planner, after(2));
    let mut most = Vec::new();
    for model in [4, 2] {
        crowded(&mut planner, model, after(2));
        most.push(offered(&planner, after(2)));
    }
    crowded(&mut planner, 4, after(2));
    landed(&mut planner, &[3], after(3));
    reads(&mut planner, UNREAD, after(4));
    most.push(offered(&planner, after(4)));
    gone(&mut planner, 3, after(5));
    planner.release(held(1), after(5));
    crowded(&mut planner, 5, after(5));
    most.push(offered(&planner, after(5)));
    assert_eq!(most, [549, 349, 349, 249].map(Some));
}

#[test]
fn a_refusal_lowers_nothing_that_a_device_offers_whose_memory_is_read() {
    assert_eq!(offered(&refused_beside_a_small_one(), after(3)), Some(TOTAL - TOTAL / 10));
}

#[test]
fn a_load_that_has_not_begun_is_not_counted_among_what_a_refused_model_lay_beside() {
    let mut planner = offered_by(UNREAD, &[SMALL, 300, 200]);
    for model in 1..=3 {
        owes(&mut planner, model, 1_000, after(1));
    }
    assert_eq!(directed(&mut planner, after(1)).len(), 3);
    planner.hear(after(1), Happening::Load { hosting: held(1), news: LoadNews::Began });
    crowded(&mut planner, 2, after(1));
    planner.hear(after(1), Happening::Unloaded { hosting: held(3) });
    planner.direct(after(1));
    assert_eq!(offered(&planner, after(1)), Some(SMALL + 300 - 1));
}
