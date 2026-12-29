use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::hung::{Failing, LONGEST_PAUSE, LoadNews, PAUSE_AT_FIRST, pause};
use sift_plan::lodgings::Supply;
use sift_plan::planner::{Happening, Planner, failing, load_began};

use crate::renewal::{HOSTING, priced, told_to_load};

const AN_INSTANT: Duration = Duration::from_nanos(1);

fn fail(planner: &mut Planner, now: Moment) {
    assert!(told_to_load(planner, now) > 0);
    planner.hear(now, Happening::Unloaded { hosting: HOSTING });
    planner.hear(now, Happening::Load { hosting: HOSTING, news: LoadNews::Failed });
}

fn listed(planner: &Planner, now: Moment) -> bool {
    planner.situation(now).footings.contains_key(&HOSTING)
}

fn paused_until(planner: &mut Planner, from: Moment, span: Duration) -> Moment {
    let over = from.after(span);
    let just_before = from.after(span.saturating_sub(AN_INSTANT));
    assert!(!planner.lapse(just_before) && !listed(planner, just_before), "over before {span:?}");
    assert!(planner.lapse(over) && listed(planner, over), "not over after {span:?}");
    over
}

#[test]
fn a_pause_doubles_with_each_failure_in_a_row_up_to_the_longest() {
    let seconds = [0, 1, 2, 3, 4, 5, 6, 40, u32::MAX].map(|failures| pause(failures).as_secs());
    assert_eq!(seconds, [10, 10, 20, 40, 80, 160, 300, 300, 300]);
    assert_eq!([pause(1), pause(u32::MAX)], [PAUSE_AT_FIRST, LONGEST_PAUSE]);
}

#[test]
fn a_place_whose_load_failed_is_in_no_plan_until_its_pause_is_over_and_each_failure_in_a_row_doubles_it() {
    let mut planner = priced();
    let mut now = Moment::at(0);
    for failures in 1..=7 {
        fail(&mut planner, now);
        assert_eq!(failing(&planner, HOSTING).map(|failing| failing.times), Some(failures));
        now = paused_until(&mut planner, now, pause(failures));
    }
}

#[test]
fn a_load_counts_from_its_first_sign_and_a_place_that_does_not_load_has_no_such_moment() {
    let mut planner = priced();
    let (first, later) = (Moment::at(0).after(PAUSE_AT_FIRST), Moment::at(0).after(LONGEST_PAUSE));
    assert_eq!(load_began(&planner, HOSTING), None);
    assert!(told_to_load(&mut planner, Moment::at(0)) > 0);
    assert_eq!(load_began(&planner, HOSTING), None);
    planner.hear(first, Happening::Load { hosting: HOSTING, news: LoadNews::Began });
    planner.hear(later, Happening::Load { hosting: HOSTING, news: LoadNews::Began });
    assert_eq!(load_began(&planner, HOSTING), Some(first));
}

#[test]
fn a_load_that_lands_ends_the_count_and_a_model_named_anew_keeps_it() {
    let mut planner = priced();
    fail(&mut planner, Moment::at(0));
    let over = paused_until(&mut planner, Moment::at(0), PAUSE_AT_FIRST);
    planner.supply(over, Supply::Anew { hosting: HOSTING });
    assert_eq!(failing(&planner, HOSTING), Some(Failing { times: 1, until: None }));
    assert!(told_to_load(&mut planner, over) > 0);
    planner.hear(over, Happening::Loaded { hosting: HOSTING });
    assert_eq!(failing(&planner, HOSTING), None);
}
