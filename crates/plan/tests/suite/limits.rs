use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::backlog::Backlog;
use sift_plan::hosting::{Hosting, MOST_HOSTED, ModelId};
use sift_plan::hung::{PIECE_RUNS, Retrial, WORKER_SILENT, judged, silent};
use sift_plan::measure::Clocked;
use sift_plan::order::{InHand, Waits, next_call};
use sift_plan::planner::{Happening, Planner};
use sift_plan::sizes::CallSizes;

use crate::{TEXT, card, on};

const fn at(model: u32) -> Hosting {
    on(ModelId(model), card(0))
}

const fn owed(units: u64) -> Backlog {
    Backlog { units, searches: 0, worth: 1.0, head: 1.0, since: Moment::at(0) }
}

#[test]
fn a_planner_remembers_the_demand_of_no_more_models_than_it_may_host() {
    let mut planner = Planner::default();
    let now = Moment::at(0);
    for model in 0..=u32::try_from(MOST_HOSTED).unwrap_or(0) {
        let hosting = at(model);
        planner.hear(now, Happening::Waits { model: hosting.model, backlog: owed(1) });
        planner.hear(now, Happening::Sought { model: hosting.model, stay: Duration::from_secs(1) });
        planner.hear(now, Happening::Ran { hosting, units: 1, took: Duration::from_secs(1) });
        planner.hear(now, Happening::Began { hosting });
    }
    let situation = planner.situation(now);
    let kept = [situation.backlogs.len(), situation.wanted.len(), situation.calls.len(), situation.engaged.len()];
    assert_eq!(kept, [MOST_HOSTED; 4]);
}

#[test]
fn no_call_is_chosen_for_a_device_that_has_one_in_hand() {
    let waits = [Waits { model: TEXT, search: true, each: 1.0, backlog: owed(1) }];
    let chosen = |searches, bulk| next_call(&waits, InHand { searches, bulk }, Moment::at(0));
    assert_eq!([chosen(0, 0), chosen(1, 0), chosen(0, 1)], [Some(0), None, None]);
}

#[test]
fn a_hosting_with_two_calls_begun_is_engaged_until_both_are_over() {
    let mut planner = Planner::default();
    let now = Moment::at(0);
    let happenings = [
        Happening::Began { hosting: at(1) },
        Happening::Began { hosting: at(1) },
        Happening::Over { hosting: at(1) },
        Happening::Over { hosting: at(1) },
    ];
    let seen = happenings.map(|happening| {
        planner.hear(now, happening);
        planner.situation(now).engaged.contains(&at(1))
    });
    assert_eq!(seen, [true, true, true, false]);
}

#[test]
fn who_was_not_heard_for_ten_seconds_is_silent() {
    let heard = Moment::at(1);
    let after = |span: Duration| silent(heard, heard.after(span));
    assert_eq!([after(WORKER_SILENT.saturating_sub(Duration::from_nanos(1))), after(WORKER_SILENT)], [false, true]);
}

#[test]
fn a_piece_is_tried_alone_until_its_last_run_and_then_refused() {
    let runs = [0, PIECE_RUNS.saturating_sub(1), PIECE_RUNS, PIECE_RUNS.saturating_add(1)];
    assert_eq!(runs.map(judged), [Retrial::Alone, Retrial::Alone, Retrial::Refused, Retrial::Refused]);
}

#[test]
fn a_clock_counts_the_calls_that_carried_units() {
    let mut clocked = Clocked::guessed(1.0);
    for units in [0, 2, 0, 3] {
        clocked.take(units, 1.0);
    }
    assert_eq!(clocked.calls(), 2);
}

#[test]
fn a_call_that_took_no_time_proves_nothing_about_the_size_beside_it() {
    let mut sizes = CallSizes::new(vec![8, 16]);
    let mut present_after = |present: f64| {
        for _ in 0..64 {
            let size = sizes.choose();
            sizes.take(size, if size == 16 { 0.5 } else { present });
        }
        sizes.present()
    };
    assert_eq!([present_after(0.0), present_after(1.0)], [8, 16]);
}
