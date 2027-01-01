use sift_core::score::{Scale, impact, rarity, weighed};
use sift_testkit::seeded::Seeded;

const MOST_COUNTED: u32 = 1 << 16;
const MOST_LENGTH: u32 = 1 << 24;

#[test]
fn occurrences_are_counted_up_to_the_most_and_not_beyond() {
    assert_eq!([impact(MOST_COUNTED, 9_211_449, 1), impact(MOST_COUNTED + 1, 9_211_449, 1)], [2, 2]);
    assert_eq!([impact(MOST_COUNTED - 1, 9_211_308, 1), impact(MOST_COUNTED, 9_211_308, 1)], [2, 3]);
}

#[test]
fn a_target_is_counted_up_to_the_most_and_not_beyond() {
    assert_eq!([impact(1, 9_189_604, MOST_COUNTED), impact(1, 9_189_604, MOST_COUNTED + 1)], [2, 2]);
    assert_eq!([impact(1, 9_189_601, MOST_COUNTED - 1), impact(1, 9_189_601, MOST_COUNTED)], [2, 3]);
}

#[test]
fn a_length_is_counted_up_to_the_most_and_not_beyond() {
    assert_eq!([impact(12_847, MOST_LENGTH, 43), impact(12_847, MOST_LENGTH + 1, 43)], [10, 10]);
    assert_eq!([impact(61_907, MOST_LENGTH - 1, 35), impact(61_907, MOST_LENGTH, 35)], [33, 32]);
}

const LEG: usize = 200;

fn drawn(seeded: &mut Seeded, bound: u32) -> f64 {
    f64::from(u32::try_from(seeded.below(u64::from(bound))).unwrap_or(u32::MAX))
}

#[test]
fn scores_that_are_all_one_and_the_same_stand_at_nought_whatever_their_last_bits() {
    let lone = (1_000..1_400_u64).filter(|passages| {
        let score = weighed(rarity(*passages, 500), 191);
        let scale = Scale::of(&[score; LEG], 0);
        scale.scaled(score).to_bits() != 0.0_f64.to_bits() || scale.scaled(score * 2.0) != 0.0
    });
    assert_eq!(lone.collect::<Vec<u64>>(), Vec::<u64>::new());
}

#[test]
fn scores_beside_passages_that_scored_nothing_are_spread_by_them() {
    let scale = Scale::of(&[3.0, 3.0], 2);
    assert_eq!((scale.scaled(3.0), scale.scaled(0.0), scale.scaled(1.5)), (1.0, -1.0, 0.0));
    let alone = Scale::of(&[], 0);
    assert_eq!((alone.scaled(7.0), Scale::of(&[], 3).scaled(7.0)), (0.0, 0.0));
}

#[test]
fn two_scores_stand_exactly_one_above_and_one_below_whatever_their_sizes() {
    let mut seeded = Seeded::new(4_117);
    for _ in 0..2_000 {
        let low = drawn(&mut seeded, 1_000_000) / 977.0;
        let high = low + drawn(&mut seeded, 1_000_000).max(1.0) / 313.0;
        let scale = Scale::of(&[high, low], 0);
        assert_eq!((scale.scaled(high), scale.scaled(low)), (1.0, -1.0), "{high} {low}");
    }
}

#[test]
fn a_scale_keeps_nine_places_of_a_score_and_no_nought_below_nought() {
    let scale = Scale::of(&[-1.0, 1.0], 0);
    assert_eq!((scale.scaled(0.25), scale.scaled(0.123_456_789_4)), (0.25, 0.123_456_789));
    assert_eq!(scale.scaled(-1e-12).to_bits(), 0.0_f64.to_bits());
}

#[test]
fn a_scale_keeps_the_order_of_its_scores() {
    let mut seeded = Seeded::new(90_210);
    let mut scores: Vec<f64> = (0..LEG).map(|_| drawn(&mut seeded, 5_000) / 7.0).collect();
    let scale = Scale::of(&scores, 3);
    scores.sort_by(f64::total_cmp);
    let scaled: Vec<f64> = scores.iter().map(|score| scale.scaled(*score)).collect();
    assert!(scaled.is_sorted(), "{scaled:?}");
    assert!(scaled.first() < scaled.last(), "{scaled:?}");
}

#[test]
fn single_precision_scores_apart_by_their_last_bit_alone_are_not_spread() {
    for score in [5.0_f32, -5.0, 1.0, 12_345.678] {
        let next = score.next_up();
        let scale = Scale::of_singles(&[score, next]);
        assert_eq!((scale.scaled(f64::from(score)), scale.scaled(f64::from(next))), (0.0, 0.0), "{score}");
    }
    let apart = Scale::of_singles(&[5.0, 5.000_002]);
    assert_eq!((apart.scaled(5.0), apart.scaled(f64::from(5.000_002_f32))), (-1.0, 1.0));
    let doubles = Scale::of(&[5.0, f64::from(5.0_f32.next_up())], 0);
    assert_eq!(doubles.scaled(5.0), -1.0);
}
