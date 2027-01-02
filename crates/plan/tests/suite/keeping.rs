use std::time::Duration;

use sift_plan::hosting::{DeviceId, DevicePlace, ModelId};
use sift_plan::planner::Happening;
use sift_plan::reckoning::Directive;
use sift_plan::shifts::replanned;
use sift_plan::situation::Standings;

use crate::turns::{PAGE_THERE, asked, page_takes_the_card, small_card, stands_ready, with_text_in};
use crate::weighing::{after, directed, held, landed, offered_by, owes, priced, reads};
use crate::{DESCRIBING, PAGE, RANKING, READING, Sketch, TEXT, card, on, tenths};

const PROCESSOR: DeviceId = DeviceId { machine: 0, place: DevicePlace::Processor };
const LITTLE: f64 = 1.0;
const MUCH: f64 = 1_000.0;

fn beside_a_reader_at_work(budget: u64, worth: f64) -> Sketch {
    let mut sketch = Sketch::new()
        .device(card(0), tenths(budget))
        .footing(on(TEXT, card(0)), 8, [3.0, 1_000.0, 2.0])
        .footing(on(READING, card(0)), 4, [3.0, 10.0, 4.0])
        .footing(on(DESCRIBING, card(0)), 2, [5.0, 10.0, 4.0])
        .backlog(READING, 100, worth)
        .backlog(DESCRIBING, 100, 100.0);
    for (model, size) in [(TEXT, 8), (READING, 4)] {
        stands_ready(&mut sketch, on(model, card(0)), size);
    }
    sketch.situation.wanted.insert(TEXT);
    sketch
}

const fn describing_for(left: ModelId) -> [Directive; 2] {
    let load = Directive::Load { hosting: on(DESCRIBING, card(0)), size: 2 };
    [Directive::Unload { hosting: on(left, card(0)) }, load]
}

#[test]
fn work_that_fits_beside_the_model_a_stay_keeps_puts_out_work_worth_less_or_waits() {
    assert_eq!(asked(&beside_a_reader_at_work(90, LITTLE)), describing_for(READING));
    assert_eq!(asked(&beside_a_reader_at_work(80, LITTLE)), describing_for(READING));
    assert_eq!(asked(&beside_a_reader_at_work(80, MUCH)), []);
}

#[test]
fn a_model_that_no_stay_keeps_leaves_for_work_though_that_would_fit_beside_it() {
    let mut sketch = beside_a_reader_at_work(80, MUCH);
    sketch.situation.wanted.clear();
    assert_eq!(asked(&sketch), describing_for(TEXT));
}

fn small_card_and_processor() -> Sketch {
    let there = on(PAGE, PROCESSOR);
    with_text_in(
        small_card().device(PROCESSOR, tenths(320)).footing(there, 4, [2.0, 1.0, 4.0]).backlog(PAGE, 200, 100.0),
    )
}

#[test]
fn work_that_never_fits_beside_the_model_a_stay_keeps_waits_for_its_card_and_goes_to_no_processor() {
    let mut sketch = small_card_and_processor();
    sketch.situation.wanted.insert(TEXT);
    assert_eq!(asked(&sketch), []);
    sketch.situation.wanted.clear();
    assert_eq!(asked(&sketch), page_takes_the_card());
}

#[test]
fn work_that_no_card_can_take_goes_to_the_processor_whatever_a_stay_keeps() {
    let mut sketch = small_card_and_processor();
    sketch.situation.wanted.insert(TEXT);
    sketch.situation.footings.remove(&on(PAGE, card(0)));
    assert_eq!(asked(&sketch), [Directive::Load { hosting: on(PAGE, PROCESSOR), size: 4 }]);
}

fn two_copies(second: u64) -> Sketch {
    let mut sketch = small_card().device(card(1), tenths(second)).backlog(PAGE, 200, 100.0);
    sketch = sketch.footing(on(TEXT, card(1)), 8, [2.0, 1_000.0, 2.0]).footing(on(PAGE, card(1)), 4, [2.0, 20.0, 4.0]);
    for place in [card(0), card(1)] {
        stands_ready(&mut sketch, on(TEXT, place), 8);
    }
    sketch.situation.calls.insert(PAGE, 200);
    sketch.situation.wanted.insert(TEXT);
    sketch
}

#[test]
fn of_two_copies_of_a_search_model_only_the_one_on_the_card_with_more_room_is_kept_from_work() {
    let page_takes = |place| {
        let (gone, page) = (on(TEXT, card(place)), on(PAGE, card(place)));
        [Directive::Unload { hosting: gone }, Directive::Load { hosting: page, size: 4 }]
    };
    assert_eq!(asked(&two_copies(39)), page_takes(0));
    assert_eq!(asked(&two_copies(35)), page_takes(1));
    assert_eq!(asked(&two_copies(36)), page_takes(1));
}

#[test]
fn a_copy_that_still_loads_does_not_free_the_one_that_answers_the_next_search_meanwhile() {
    let mut sketch = two_copies(39);
    for footing in sketch.situation.footings.entry(on(TEXT, card(1))).or_default() {
        footing.ready = Duration::from_secs(1);
    }
    assert_eq!(asked(&sketch), []);
}

#[test]
fn a_search_that_needs_room_takes_it_from_work_before_it_takes_it_from_the_model_of_another_search() {
    let mut sketch = with_text_in(small_card().device(card(0), tenths(40)).backlog(PAGE, 200, 100.0)).sought(RANKING);
    sketch = sketch.footing(on(RANKING, card(0)), 10, [2.0, 1_000.0, 1.0]);
    stands_ready(&mut sketch, on(PAGE, card(0)), 4);
    sketch.situation.wanted.insert(TEXT);
    let ranking = Directive::Load { hosting: on(RANKING, card(0)), size: 10 };
    assert_eq!(asked(&sketch), [Directive::Unload { hosting: on(PAGE, card(0)) }, ranking]);
}

#[test]
fn a_model_that_a_stay_keeps_is_not_loaded_anew_at_a_faster_size_for_work_of_its_own() {
    let faster = Directive::Load { hosting: on(TEXT, card(0)), size: 32 };
    let mut sketch = with_text_in(small_card().backlog(TEXT, 1_000_000, 100.0));
    sketch = sketch.footing(on(TEXT, card(0)), 32, [3.0, 10_000.0, 2.0]);
    assert_eq!(asked(&sketch), [Directive::Unload { hosting: on(TEXT, card(0)) }, faster]);
    sketch.situation.wanted.insert(TEXT);
    assert_eq!(asked(&sketch), []);
}

#[test]
fn a_model_with_a_waiting_search_is_not_planned_at_a_faster_size_though_no_stay_keeps_it() {
    let there = on(TEXT, card(0));
    let mut sketch = with_text_in(small_card().backlog(TEXT, 1_000_000, 1.0)).footing(there, 32, [3.0, 10_000.0, 2.0]);
    let planned = |planning: &Sketch| {
        let held = Standings::of(&planning.situation.loaded);
        replanned(&planning.situation, &held, 0.1).standings.sized(there)
    };
    assert_eq!(planned(&sketch), Some(32));
    sketch.situation.pressing.insert(TEXT);
    sketch.situation.backlogs.entry(TEXT).and_modify(|backlog| backlog.searches = 1);
    assert_eq!(planned(&sketch), Some(8));
}

fn kept_out(sketch: &Sketch) -> bool {
    sketch.situation.kept_out(PAGE)
}

#[test]
fn work_is_kept_out_by_a_search_model_only_where_it_would_fit_without_it_and_nowhere_beside_it() {
    let mut sketch = with_text_in(small_card().backlog(PAGE, 200, 100.0));
    assert!(!kept_out(&sketch), "no stay keeps the model");
    sketch.situation.wanted.insert(TEXT);
    assert!(kept_out(&sketch));
    let roomy = sketch.device(card(0), tenths(40));
    assert!(!kept_out(&roomy), "both fit exactly");
    let tight = roomy.device(card(0), tenths(39));
    assert!(kept_out(&tight));
    let elsewhere = tight.device(card(1), tenths(20)).footing(on(PAGE, card(1)), 4, [2.0, 20.0, 4.0]);
    assert!(!kept_out(&elsewhere), "another card takes it");
}

#[test]
fn work_that_no_longer_waits_or_lies_loaded_or_is_searched_for_is_not_told_as_kept_out() {
    let kept = || {
        let mut sketch = with_text_in(small_card().backlog(PAGE, 200, 100.0));
        sketch.situation.wanted.insert(TEXT);
        sketch
    };
    assert!(kept_out(&kept()));
    assert!(!kept_out(&kept().backlog(PAGE, 0, 0.0)));
    let mut lying = kept();
    stands_ready(&mut lying, PAGE_THERE, 4);
    assert!(!kept_out(&lying));
    assert!(!kept_out(&kept().sought(PAGE)));
    let mut unpriced = kept();
    unpriced.situation.footings.remove(&PAGE_THERE);
    assert!(!kept_out(&unpriced));
}

#[test]
fn the_processor_is_no_place_for_work_that_a_search_model_keeps_out_of_its_card_and_is_one_where_no_card_serves() {
    let mut sketch = small_card_and_processor();
    sketch.situation.wanted.insert(TEXT);
    assert!(kept_out(&sketch));
    sketch.situation.outrun.insert(PAGE_THERE);
    assert!(!kept_out(&sketch));
}

#[test]
fn a_second_copy_of_a_search_model_keeps_no_work_out_of_its_card() {
    let mut sketch = two_copies(35);
    sketch.situation.footings.remove(&PAGE_THERE);
    assert!(!kept_out(&sketch));
    sketch.situation.loaded.remove(&on(TEXT, card(0)));
    assert!(kept_out(&sketch));
}

#[test]
fn a_search_puts_out_a_model_at_work_only_once_its_own_then_finds_room() {
    let mut planner = priced(&[400, 400, 400]);
    landed(&mut planner, &[1], after(1));
    planner.hear(after(1), Happening::Ran { hosting: held(1), units: 1, took: Some(Duration::from_millis(1)) });
    reads(&mut planner, 600, after(2));
    owes(&mut planner, 2, 100, after(2));
    assert_eq!(directed(&mut planner, after(2)), [Directive::Load { hosting: held(2), size: 1 }]);
    reads(&mut planner, 200, after(3));
    planner.hear(after(3), Happening::Sought { model: ModelId(3), stay: Duration::from_secs(20) });
    assert_eq!(directed(&mut planner, after(3)), [], "what loads counts twice until it has landed");
    planner.hear(after(4), Happening::Loaded { hosting: held(2) });
    reads(&mut planner, 200, after(4));
    assert_eq!(directed(&mut planner, after(4)), [Directive::Unload { hosting: held(1) }]);
}

#[test]
fn small_work_does_not_take_the_room_that_a_search_waits_for_while_another_model_loads() {
    let mut planner = offered_by(2_000, &[400, 700, 800, 100]);
    landed(&mut planner, &[1], after(1));
    planner.hear(after(1), Happening::Ran { hosting: held(1), units: 1, took: Some(Duration::from_millis(1)) });
    reads(&mut planner, 1_600, after(2));
    owes(&mut planner, 2, 100, after(2));
    assert_eq!(directed(&mut planner, after(2)), [Directive::Load { hosting: held(2), size: 1 }]);
    reads(&mut planner, 1_100, after(3));
    owes(&mut planner, 4, 1_000, after(3));
    planner.hear(after(3), Happening::Sought { model: ModelId(3), stay: Duration::from_secs(20) });
    assert_eq!(directed(&mut planner, after(3)), []);
    planner.hear(after(4), Happening::Unsought { model: ModelId(3) });
    assert_eq!(directed(&mut planner, after(4)), [Directive::Load { hosting: held(4), size: 1 }]);
}
