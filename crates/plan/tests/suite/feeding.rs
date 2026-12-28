use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::backlog::Backlog;
use sift_plan::hosting::{DeviceId, DevicePlace, Hosting, ModelGroup};
use sift_plan::lodgings::Supply;
use sift_plan::planner::{Happening, Planner, Reason};
use sift_plan::prices::{Price, Prices};
use sift_plan::reckoning::Directive;
use sift_plan::shifts::replanned;
use sift_plan::situation::Standings;

use crate::{GB, Sketch, TEXT, card, on};

const PROCESSOR: DeviceId = DeviceId { machine: 0, place: DevicePlace::Processor };
const TOTAL: u64 = 10_000;
const SLOW: Hosting = on(TEXT, PROCESSOR);
const FAST: Hosting = on(TEXT, card(0));
const WORK: Happening = Happening::Waits {
    model: TEXT,
    backlog: Backlog { units: 1_000_000, searches: 0, worth: 1.0, head: 1.0, since: Moment::at(0) },
};

fn standing(lodged: &[Hosting], processor_a_second: f64) -> Vec<Hosting> {
    let mut sketch = Sketch::new()
        .device(card(0), GB)
        .device(card(1), GB)
        .device(PROCESSOR, GB)
        .footing(FAST, 1, [0.5, 100.0, 0.0])
        .footing(on(TEXT, card(1)), 1, [0.5, 20.0, 0.0])
        .footing(SLOW, 1, [0.5, processor_a_second, 0.0])
        .backlog(TEXT, 1_000_000, 1.0);
    for hosting in lodged {
        sketch.situation.loaded.insert(*hosting, 1);
    }
    replanned(&sketch.situation, &Standings::of(&sketch.situation.loaded), 0.1).standings.hostings().collect()
}

#[test]
fn the_processor_serves_no_model_that_a_card_holds_however_fast_it_is() {
    let cards = [FAST, on(TEXT, card(1))];
    assert_eq!(standing(&[FAST], 100.0), cards);
    assert_eq!(standing(&[FAST, SLOW], 100.0), cards);
    assert_eq!(standing(&[FAST, SLOW], 1.0), cards);
}

#[test]
fn a_model_on_the_processor_keeps_its_place_there_until_a_card_holds_it() {
    assert_eq!(standing(&[SLOW], 1.0), [FAST, on(TEXT, card(1)), SLOW]);
    assert_eq!(standing(&[SLOW, on(TEXT, card(1))], 1.0), [FAST, on(TEXT, card(1))]);
}

#[test]
fn a_model_whose_cards_cannot_take_it_goes_to_the_processor() {
    let sketch = Sketch::new()
        .device(card(0), GB)
        .device(card(1), GB)
        .device(PROCESSOR, GB)
        .footing(SLOW, 1, [0.5, 1.0, 0.0])
        .backlog(TEXT, 1_000, 1.0);
    let cards = [(FAST, 1), (on(TEXT, card(1)), 1)].into_iter().collect();
    let planned = replanned(&sketch.situation, &Standings::of(&cards), 0.1);
    assert_eq!(planned.standings.hostings().collect::<Vec<_>>(), [FAST, on(TEXT, card(1)), SLOW]);
}

#[test]
fn without_a_card_the_processor_serves() {
    let sketch = Sketch::new().device(PROCESSOR, GB).footing(SLOW, 1, [0.5, 1.0, 0.0]).backlog(TEXT, 1_000, 1.0);
    let planned = replanned(&sketch.situation, &Standings::of(&sketch.situation.loaded), 0.1);
    assert_eq!(planned.standings.hostings().collect::<Vec<_>>(), [SLOW]);
}

fn came(planner: &mut Planner, hosting: Hosting, a_second: f64) {
    let now = Moment::at(0);
    planner.supply(now, Supply::Came { device: hosting.device, total: TOTAL });
    planner.supply(now, Supply::Read { device: hosting.device, free: TOTAL });
    let price = Price { size: 1, bytes: 100, each: a_second.recip(), built: true };
    let load = Duration::from_secs(1);
    let prices = Prices { group: ModelGroup(0), searched: true, sizes: vec![price], load, build: Duration::ZERO };
    planner.supply(now, Supply::Priced { hosting, prices });
}

fn told(planner: &mut Planner) -> Vec<(Directive, Reason)> {
    planner.direct(Moment::at(0)).into_iter().map(|one| (one.directive, one.reason)).collect()
}

fn on_the_processor_with_a_card_loading() -> Planner {
    let mut planner = Planner::default();
    let now = Moment::at(0);
    came(&mut planner, SLOW, 1.0);
    planner.hear(now, WORK);
    assert_eq!(told(&mut planner), [(Directive::Load { hosting: SLOW, size: 1 }, Reason::Work)]);
    planner.hear(now, Happening::Loaded { hosting: SLOW });
    assert_eq!(told(&mut planner), [], "a model that lies on the processor alone stays there");
    came(&mut planner, FAST, 1_000.0);
    assert_eq!(told(&mut planner), [(Directive::Load { hosting: FAST, size: 1 }, Reason::Work)]);
    planner
}

#[test]
fn a_copy_on_the_processor_leaves_once_a_card_serves_the_model_and_not_before() {
    let mut planner = on_the_processor_with_a_card_loading();
    assert_eq!(told(&mut planner), []);
    planner.hear(Moment::at(0), Happening::Loaded { hosting: FAST });
    assert_eq!(told(&mut planner), [(Directive::Unload { hosting: SLOW }, Reason::Spare)]);
    assert_eq!(told(&mut planner), []);
}

#[test]
fn a_copy_on_the_processor_with_a_call_in_hand_gets_no_further_call_and_leaves_when_that_has_ended() {
    let mut planner = on_the_processor_with_a_card_loading();
    let now = Moment::at(0);
    planner.hear(now, Happening::Began { hosting: SLOW });
    planner.hear(now, Happening::Loaded { hosting: FAST });
    assert_eq!(told(&mut planner), []);
    assert_eq!(planner.draining().iter().copied().collect::<Vec<_>>(), [SLOW]);
    planner.hear(now, Happening::Ran { hosting: SLOW, units: 1, took: Duration::from_secs(1) });
    assert_eq!(told(&mut planner), [(Directive::Unload { hosting: SLOW }, Reason::Spare)]);
}

#[test]
fn a_copy_on_a_card_that_the_plan_no_longer_counts_on_stays_beside_the_one_on_another_card() {
    let now = Moment::at(0);
    let beside = on(TEXT, card(1));
    let mut planner = Planner::default();
    came(&mut planner, FAST, 100.0);
    came(&mut planner, beside, 100.0);
    planner.hear(now, WORK);
    planner.hear(now, Happening::Sought { model: TEXT, stay: Duration::from_mins(5) });
    let loads = [FAST, beside].map(|hosting| (Directive::Load { hosting, size: 1 }, Reason::Search));
    assert_eq!(told(&mut planner), loads);
    planner.hear(now, Happening::Loaded { hosting: beside });
    assert_eq!(told(&mut planner), []);
    planner.hear(now, Happening::Loaded { hosting: FAST });
    assert_eq!(told(&mut planner), []);
    assert_eq!(planner.situation(now).loaded.into_keys().collect::<Vec<_>>(), [FAST, beside]);
}
