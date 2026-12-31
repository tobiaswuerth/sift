use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::sizes::CallSizes;
use sift_plan::stay::{FIRST_STAY, SearchGaps};
use sift_testkit::seeded::Seeded;

fn a_unit(size: u64) -> f64 {
    let size = Duration::from_secs(size).as_secs_f64();
    (40_000.0 / size + 2.0 + size / 4_000.0) / 1_000_000.0
}

fn noisy(seeded: &mut Seeded) -> f64 {
    0.95 + Duration::from_millis(seeded.below(100)).as_secs_f64()
}

#[test]
fn call_sizes_climb_to_the_fastest_size_and_then_try_its_neighbours_ever_more_seldom() {
    let ladder: Vec<u64> = (10..=17).map(|power| 1_u64 << power).collect();
    let mut seeded = Seeded::new(17);
    let mut sizes = CallSizes::new(ladder);
    let mut used = Vec::new();
    for _ in 0..4_000 {
        let size = sizes.choose();
        sizes.take(size, a_unit(size) * noisy(&mut seeded));
        used.push(size);
    }
    let away = |calls: &[u64]| calls.iter().filter(|size| **size != 16_384).count();
    let (early, late) = used.split_at(used.len() / 2);
    assert_eq!((sizes.present(), sizes.asked(), used.len()), (16_384, used.last().copied().unwrap_or(0), 4_000));
    assert!(away(late) * 4 < away(early) && away(late) < 100, "{} early, {} late", away(early), away(late));
}

#[test]
fn a_size_beside_the_present_one_is_asked_until_a_call_of_that_size_ran() {
    let mut sizes = CallSizes::new(vec![1, 2, 4]);
    assert_eq!([sizes.asked(), sizes.choose(), sizes.choose()], [1, 1, 2]);
    sizes.take(1, 0.5);
    assert_eq!([sizes.choose(), sizes.asked(), sizes.present()], [2, 2, 1]);
    sizes.take(2, 0.25);
    assert_eq!([sizes.choose(), sizes.present()], [1, 1]);
}

#[test]
fn a_size_that_is_faster_in_pair_after_pair_becomes_the_present_one_and_a_slower_one_never() {
    let run = |beside: f64| {
        let mut sizes = CallSizes::new(vec![8, 16]);
        for _ in 0..64 {
            let size = sizes.choose();
            sizes.take(size, if size == 16 { beside } else { 1.0 });
        }
        sizes.present()
    };
    assert_eq!([run(0.5), run(1.0), run(2.0)], [16, 8, 8]);
}

#[test]
fn a_call_is_counted_by_its_own_size_whatever_was_asked() {
    let mut sizes = CallSizes::new(vec![8, 16, 32]);
    assert_eq!([sizes.choose(), sizes.choose()], [8, 16]);
    for units in [0, 1, 8, 17, 32, 1 << 40] {
        sizes.take(units, 0.001);
    }
    assert_eq!([sizes.asked(), sizes.present()], [16, 8]);
    sizes.take(9, 0.5);
    assert_eq!(sizes.choose(), 8);
    sizes.take(8, 1.0);
    sizes.take(8, 1.0);
    assert_eq!([sizes.choose(), sizes.present()], [8, 8]);
}

#[test]
fn a_ladder_of_one_size_or_none_asks_that_size_always() {
    let (mut one, mut none) = (CallSizes::new(vec![64, 64]), CallSizes::new(Vec::new()));
    for _ in 0..8 {
        one.take(64, 0.1);
        none.take(3, 0.1);
        assert_eq!([one.choose(), one.present(), none.choose(), none.present()], [64, 64, 1, 1]);
    }
}

fn searched(gaps: &[u64]) -> SearchGaps {
    let mut seen = SearchGaps::default();
    let mut at = Moment::at(0);
    seen.mark(at);
    for gap in gaps {
        at = at.after(Duration::from_secs(*gap));
        seen.mark(at);
    }
    seen
}

#[test]
fn before_any_gap_is_known_the_models_of_a_search_stay_five_minutes() {
    assert_eq!((searched(&[]).stay(), FIRST_STAY), (Duration::from_mins(5), Duration::from_mins(5)));
}

#[test]
fn a_home_that_asks_every_few_minutes_keeps_its_models_and_one_that_asks_once_a_day_frees_them_at_once() {
    let often = searched(&[120, 200, 90, 250].repeat(16));
    let seldom = searched(&[86_400, 90_000]);
    let mixed = searched(&[30, 40, 86_400, 20, 50, 90_000, 35]);
    assert_eq!(
        (often.stay(), seldom.stay(), mixed.stay()),
        (Duration::from_mins(5), Duration::ZERO, Duration::from_mins(5))
    );
}

#[test]
fn quick_searches_never_shorten_the_first_five_minutes() {
    let once = searched(&[3]);
    let few = searched(&[120, 200, 90, 250, 200]);
    let many = searched(&[3].repeat(64));
    let in_bursts = searched(&[[1].repeat(20), vec![3_600]].concat().repeat(4));
    assert_eq!([once.stay(), few.stay(), many.stay(), in_bursts.stay()], [Duration::from_mins(5); 4]);
}

#[test]
fn a_pause_longer_than_five_minutes_is_stayed_through_only_where_most_searches_come_sooner() {
    let every_six = searched(&[360].repeat(64));
    let at_times = searched(&[[290].repeat(60), vec![301; 4]].concat());
    assert_eq!((every_six.stay(), at_times.stay()), (Duration::ZERO, Duration::from_secs(301)));
}

fn cost(gaps: &[u64], stay: u64) -> u64 {
    let first = (gaps.len() < 64).then_some(&300);
    gaps.iter().chain(first).map(|gap| if *gap <= stay { *gap } else { stay.saturating_add(300) }).sum()
}

#[test]
fn a_model_stays_nothing_or_five_minutes_or_longer_whichever_costs_least_over_the_gaps_seen() {
    let mut seeded = Seeded::new(775);
    for round in 0..400_u64 {
        let longest = [2, 300, 600, 2_000].get(usize::try_from(round % 4).unwrap_or(0)).copied().unwrap_or(300);
        let count = seeded.below(65);
        let gaps: Vec<u64> = (0..count).map(|_| seeded.below(longest + 1)).collect();
        let stay = searched(&gaps).stay();
        let least = std::iter::once(0).chain(300..=longest.max(300)).map(|span| cost(&gaps, span)).min();
        assert_eq!(Some(cost(&gaps, stay.as_secs())), least, "{gaps:?}");
        assert!(stay == Duration::ZERO || stay >= FIRST_STAY, "{stay:?} after {gaps:?}");
        assert!(longest > 2 || stay == FIRST_STAY, "{stay:?} after {gaps:?}");
    }
}
