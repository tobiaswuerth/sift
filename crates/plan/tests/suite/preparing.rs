use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::hosting::ModelGroup;
use sift_plan::hung::LoadNews;
use sift_plan::lodgings::Supply;
use sift_plan::planner::{Happening, Planner, load_usual, prepares, preparing_usual};
use sift_plan::prices::{Price, Prices};

use crate::renewal::{HOSTING, LOADED_IN, place, priced, told_to_load, unprepared};

const TOOK: Duration = Duration::from_secs(40);

fn loads(planner: &mut Planner, begun: Moment, news: &[LoadNews]) -> Moment {
    assert!(told_to_load(planner, begun) > 0);
    for one in news {
        planner.hear(begun, Happening::Load { hosting: HOSTING, news: *one });
    }
    begun.after(TOOK)
}

fn each(planner: &Planner, now: Moment) -> Option<Vec<f64>> {
    let situation = planner.situation(now);
    situation.footings.get(&HOSTING).map(|found| found.iter().map(|one| one.each).collect())
}

#[test]
fn a_load_that_prepares_its_model_says_nothing_about_how_long_a_load_takes() {
    let mut planner = priced();
    let usual = load_usual(&planner, HOSTING);
    let landed = loads(&mut planner, Moment::at(0), &[LoadNews::Began, LoadNews::Prepares]);
    assert!(prepares(&planner, HOSTING));
    planner.hear(landed, Happening::Loaded { hosting: HOSTING });
    assert_eq!((prepares(&planner, HOSTING), load_usual(&planner, HOSTING)), (false, usual));
    planner.hear(landed, Happening::Ran { hosting: HOSTING, units: 1, took: Some(Duration::ZERO) });
    planner.hear(landed, Happening::Unloaded { hosting: HOSTING });
    let landed = loads(&mut planner, landed, &[LoadNews::Began]);
    assert!(!prepares(&planner, HOSTING));
    planner.hear(landed, Happening::Loaded { hosting: HOSTING });
    assert_eq!(load_usual(&planner, HOSTING), Some(TOOK));
}

#[test]
fn a_form_that_must_be_prepared_first_is_reckoned_with_that_time_until_it_has_landed_once() {
    let (mut planner, build) = (Planner::default(), Duration::from_secs(40));
    place(&mut planner);
    planner.supply(Moment::at(0), unprepared(build));
    let whole = build.saturating_add(LOADED_IN);
    let reckoned = |of: &Planner, now: Moment| {
        let situation = of.situation(now);
        situation.footings.get(&HOSTING).and_then(|sizes| sizes.first().map(|one| [one.load, one.ready]))
    };
    assert_eq!(reckoned(&planner, Moment::at(0)), Some([whole, whole]));
    assert_eq!(told_to_load(&mut planner, Moment::at(0)), 1);
    planner.hear(Moment::at(0), Happening::Load { hosting: HOSTING, news: LoadNews::Began });
    let amid = Moment::at(0).after(Duration::from_secs(10));
    planner.hear(amid, Happening::Load { hosting: HOSTING, news: LoadNews::Prepares });
    let left = Duration::from_secs(35);
    assert_eq!((reckoned(&planner, amid), load_usual(&planner, HOSTING)), (Some([whole, left]), Some(whole)));
    assert_eq!(preparing_usual(&planner, HOSTING), Some(build));
    let landed = Moment::at(0).after(whole);
    planner.hear(landed, Happening::Loaded { hosting: HOSTING });
    planner.hear(landed, Happening::Unloaded { hosting: HOSTING });
    assert_eq!(reckoned(&planner, landed), Some([LOADED_IN, LOADED_IN]));
    assert_eq!(preparing_usual(&planner, HOSTING), None);
}

#[test]
fn a_size_that_has_landed_leaves_the_preparing_of_the_others_to_be_reckoned() {
    let (mut planner, build) = (Planner::default(), Duration::from_secs(40));
    place(&mut planner);
    let sizes = [1, 2].map(|size| Price { size, bytes: 100, each: 1e-3, built: false }).to_vec();
    let prices = Prices { group: ModelGroup(0), searched: true, sizes, load: LOADED_IN, build };
    planner.supply(Moment::at(0), Supply::Priced { hosting: HOSTING, prices });
    let landed = told_to_load(&mut planner, Moment::at(0));
    planner.hear(Moment::at(0), Happening::Load { hosting: HOSTING, news: LoadNews::Prepares });
    planner.hear(Moment::at(0), Happening::Loaded { hosting: HOSTING });
    planner.hear(Moment::at(0), Happening::Unloaded { hosting: HOSTING });
    let situation = planner.situation(Moment::at(0));
    let loads: Vec<_> =
        situation.footings.get(&HOSTING).into_iter().flatten().map(|one| (one.size, one.load)).collect();
    let wanted = [1, 2].map(|size| (size, if size == landed { LOADED_IN } else { build.saturating_add(LOADED_IN) }));
    assert_eq!(loads, wanted);
}

#[test]
fn a_call_that_only_served_counts_as_work_of_its_model_and_leaves_its_speed_as_it_was() {
    let mut planner = priced();
    let landed = loads(&mut planner, Moment::at(0), &[LoadNews::Began]);
    planner.hear(landed, Happening::Loaded { hosting: HOSTING });
    let (guessed, unused) = (each(&planner, landed), planner.situation(landed).unused);
    assert_eq!(unused.iter().copied().collect::<Vec<_>>(), [HOSTING]);
    planner.hear(landed, Happening::Began { hosting: HOSTING });
    planner.hear(landed, Happening::Ran { hosting: HOSTING, units: 4_096, took: None });
    let after = planner.situation(landed);
    assert_eq!((after.unused.len(), after.engaged.len(), each(&planner, landed) == guessed), (0, 0, true));
    planner.hear(landed, Happening::Ran { hosting: HOSTING, units: 10, took: Some(Duration::from_secs(1)) });
    assert_ne!(each(&planner, landed), guessed);
}
