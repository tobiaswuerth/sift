use std::time::Duration;

use sift_plan::hosting::Hosting;
use sift_plan::reckoning::{Directive, due, reckoned};
use sift_plan::shifts::replanned;
use sift_plan::situation::Standings;

use crate::{PAGE, RANKING, READING, Sketch, TEXT, card, on, tenths};

const TEXT_THERE: Hosting = on(TEXT, card(0));
pub(crate) const PAGE_THERE: Hosting = on(PAGE, card(0));

pub(crate) fn small_card() -> Sketch {
    Sketch::new().device(card(0), tenths(36)).footing(TEXT_THERE, 8, [2.0, 1_000.0, 2.0]).footing(
        PAGE_THERE,
        4,
        [2.0, 20.0, 4.0],
    )
}

pub(crate) fn stands_ready(sketch: &mut Sketch, hosting: Hosting, size: u32) {
    sketch.situation.loaded.insert(hosting, size);
    for footing in sketch.situation.footings.get_mut(&hosting).into_iter().flatten() {
        footing.ready = Duration::ZERO;
    }
}

pub(crate) fn with_text_in(mut sketch: Sketch) -> Sketch {
    stands_ready(&mut sketch, TEXT_THERE, 8);
    sketch
}

pub(crate) fn asked(sketch: &Sketch) -> Vec<Directive> {
    let held = Standings::of(&sketch.situation.loaded);
    due(&sketch.situation, &replanned(&sketch.situation, &held, 0.1).standings)
}

pub(crate) const fn page_takes_the_card() -> [Directive; 2] {
    [Directive::Unload { hosting: TEXT_THERE }, Directive::Load { hosting: PAGE_THERE, size: 4 }]
}

#[test]
fn a_model_kept_by_its_stay_or_whose_search_is_under_way_does_not_give_way_to_work_and_does_once_that_is_over() {
    let mut kept = with_text_in(small_card().backlog(PAGE, 200, 100.0));
    kept.situation.wanted.insert(TEXT);
    assert_eq!(asked(&kept), []);
    kept.situation.pressing.insert(TEXT);
    assert_eq!(asked(&kept), []);
    kept.situation.wanted.clear();
    assert_eq!(asked(&kept), []);
    kept.situation.pressing.clear();
    assert_eq!(asked(&kept), page_takes_the_card());
}

#[test]
fn a_search_that_waits_takes_the_card_from_a_sought_model_that_no_call_waits_for() {
    let mut sketch = with_text_in(small_card().sought(TEXT).sought(PAGE).backlog(PAGE, 1, 1.0));
    assert_eq!(asked(&sketch), []);
    sketch.situation.backlogs.entry(PAGE).and_modify(|backlog| backlog.searches = 1);
    assert_eq!(asked(&sketch), page_takes_the_card());
}

#[test]
fn of_two_places_that_end_alike_work_takes_the_one_that_keeps_the_model_of_the_last_search() {
    let elsewhere = on(PAGE, card(1));
    let mut sketch = with_text_in(small_card().backlog(PAGE, 200, 100.0)).device(card(1), tenths(36)).footing(
        elsewhere,
        4,
        [2.0, 20.0, 4.0],
    );
    sketch.situation.wanted.insert(TEXT);
    sketch.situation.calls.insert(PAGE, 200);
    assert_eq!(asked(&sketch), [Directive::Load { hosting: elsewhere, size: 4 }]);
}

#[test]
fn a_model_that_landed_for_work_is_not_put_out_for_other_work_before_it_ran_a_call() {
    let mut sketch = with_text_in(small_card().backlog(TEXT, 100_000, 1.0).backlog(PAGE, 200, 1_000.0));
    let planned = Standings::of(&sketch.situation.loaded).with(PAGE_THERE, 4);
    assert_eq!(due(&sketch.situation, &planned), page_takes_the_card());
    sketch.situation.untried.insert(TEXT_THERE);
    assert_eq!(due(&sketch.situation, &planned), []);
}

#[test]
fn work_of_one_call_is_given_one_device_and_work_of_many_is_shared() {
    let loads_for = |units: u64| {
        let mut sketch = Sketch::new().backlog(PAGE, units, 100.0);
        for number in 0..3 {
            sketch = sketch.device(card(number), tenths(36)).footing(on(PAGE, card(number)), 4, [2.0, 20.0, 4.0]);
        }
        sketch.situation.calls.insert(PAGE, 200);
        asked(&sketch).len()
    };
    assert_eq!([loads_for(200), loads_for(2_000)], [1, 3]);
}

#[test]
fn a_load_for_work_waits_until_the_search_that_waits_on_that_device_has_its_answer() {
    let mut sketch = with_text_in(small_card().device(card(0), tenths(60)).backlog(TEXT, 10, 1.0));
    sketch = sketch.backlog(PAGE, 200, 100.0).sought(TEXT);
    let planned = Standings::of(&sketch.situation.loaded).with(PAGE_THERE, 4);
    let load = Directive::Load { hosting: PAGE_THERE, size: 4 };
    assert_eq!(due(&sketch.situation, &planned), [load]);
    sketch.situation.backlogs.entry(TEXT).and_modify(|backlog| backlog.searches = 10);
    assert_eq!(due(&sketch.situation, &planned), []);
    let told = reckoned(&sketch.situation, &planned);
    assert_eq!((told.unplaced, (told.answered * 1_000.0).round()), (0, 10.0));
}

#[test]
fn a_model_that_need_not_leave_for_another_to_fit_stays() {
    let reading = on(READING, card(0));
    let mut sketch = small_card()
        .device(card(0), tenths(70))
        .footing(reading, 4, [5.0, 1_000.0, 0.0])
        .footing(PAGE_THERE, 8, [3.0, 20.0, 4.0])
        .backlog(PAGE, 200, 100.0);
    sketch.situation.loaded.insert(reading, 4);
    sketch = with_text_in(sketch);
    let planned = Standings::of(&sketch.situation.loaded).with(PAGE_THERE, 8);
    let told = due(&sketch.situation, &planned);
    assert_eq!(told, [Directive::Unload { hosting: reading }, Directive::Load { hosting: PAGE_THERE, size: 8 }]);
}

#[test]
fn a_model_whose_new_size_finds_no_room_keeps_the_size_it_has() {
    let mut sketch = with_text_in(small_card().footing(TEXT_THERE, 16, [3.0, 2_000.0, 3.0]))
        .backlog(TEXT, 100_000, 1.0)
        .backlog(PAGE, 200, 1_000.0)
        .device(card(0), tenths(40));
    stands_ready(&mut sketch, PAGE_THERE, 4);
    let planned = Standings::of(&sketch.situation.loaded).with(TEXT_THERE, 16);
    assert_eq!(due(&sketch.situation, &planned), []);
}

#[test]
fn a_search_that_waits_puts_out_a_model_that_landed_for_work_and_ran_nothing_yet() {
    let mut sketch = with_text_in(small_card().backlog(TEXT, 100_000, 1.0).backlog(PAGE, 1, 1.0).sought(PAGE));
    sketch.situation.untried.insert(TEXT_THERE);
    sketch.situation.backlogs.entry(PAGE).and_modify(|backlog| backlog.searches = 1);
    assert_eq!(asked(&sketch), page_takes_the_card());
}

#[test]
fn a_model_that_comes_back_after_its_turn_is_reckoned_with_its_load() {
    let sketch = with_text_in(small_card().backlog(TEXT, 1_000, 1.0).backlog(PAGE, 200, 1_000.0));
    let planned = Standings::of(&sketch.situation.loaded).with(PAGE_THERE, 4);
    assert_eq!(due(&sketch.situation, &planned), page_takes_the_card());
    assert_eq!((reckoned(&sketch.situation, &planned).end * 10.0).round(), 170.0);
}

#[test]
fn a_loaded_model_whose_search_is_under_way_is_not_loaded_smaller_to_let_another_in() {
    let smaller = small_card().footing(TEXT_THERE, 2, [1.0, 1_000.0, 2.0]).backlog(TEXT, 100_000, 1.0);
    let mut sketch = with_text_in(smaller).sought(PAGE);
    let beside = [
        Directive::Unload { hosting: TEXT_THERE },
        Directive::Load { hosting: PAGE_THERE, size: 4 },
        Directive::Load { hosting: TEXT_THERE, size: 2 },
    ];
    assert_eq!(asked(&sketch), beside);
    sketch = sketch.sought(TEXT);
    assert_eq!(asked(&sketch), []);
}

#[test]
fn a_model_that_landed_for_work_keeps_its_place_and_its_size_in_the_plan_until_it_ran_a_call() {
    let mut sketch = with_text_in(small_card().footing(TEXT_THERE, 16, [3.0, 9_000.0, 1.0]).backlog(TEXT, 90_000, 1.0));
    let planned = |now: &Sketch| replanned(&now.situation, &Standings::default(), 0.1).standings;
    assert_eq!(planned(&sketch).sized(TEXT_THERE), Some(16));
    sketch.situation.untried.insert(TEXT_THERE);
    assert_eq!(planned(&sketch).sized(TEXT_THERE), Some(8));
}

#[test]
fn of_two_places_of_a_model_the_one_that_answers_the_whole_search_sooner_is_held_for_it() {
    let (slow, fast, ranking) = (on(TEXT, card(0)), on(TEXT, card(1)), on(RANKING, card(0)));
    let mut sketch = Sketch::new()
        .device(card(0), tenths(20))
        .device(card(1), tenths(20))
        .footing(slow, 8, [2.0, 10.0, 0.0])
        .footing(fast, 8, [2.0, 1_000.0, 0.5])
        .footing(ranking, 10, [2.0, 1_000.0, 1.0])
        .backlog(TEXT, 100, 1.0)
        .backlog(RANKING, 1, 1.0);
    sketch.situation.loaded.extend([(slow, 8), (fast, 8)]);
    sketch.situation.backlogs.values_mut().for_each(|backlog| backlog.searches = backlog.units);
    let planned = Standings::of(&sketch.situation.loaded).with(ranking, 10);
    let swap = [Directive::Unload { hosting: slow }, Directive::Load { hosting: ranking, size: 10 }];
    assert_eq!(due(&sketch.situation, &planned), swap);
}
