use sift_core::num::{real, rounded, unit, whole};

fn exact(whole: i32, eighths: i32) -> f32 {
    f32::from(i16::try_from(whole).unwrap_or(0)) + f32::from(i16::try_from(eighths).unwrap_or(0)) / 8.0
}

#[test]
fn zero_and_small_values_round_to_zero() {
    for value in [0.0_f32, -0.0, 0.1, -0.1, 0.4999, -0.4999, 1e-30, f32::MIN_POSITIVE] {
        assert_eq!(rounded(value), 0, "{value}");
    }
}

#[test]
fn halves_round_away_from_zero() {
    let cases = [(0.5_f32, 1_i8), (-0.5, -1), (1.5, 2), (-1.5, -2), (2.5, 3), (-2.5, -3), (63.5, 64), (-63.5, -64)];
    for (value, expected) in cases {
        assert_eq!(rounded(value), expected, "{value}");
    }
}

#[test]
fn values_round_to_the_nearest_whole_number() {
    let cases = [(1.4_f32, 1_i8), (1.6, 2), (-1.4, -1), (-1.6, -2), (99.49, 99), (-99.51, -100)];
    for (value, expected) in cases {
        assert_eq!(rounded(value), expected, "{value}");
    }
}

#[test]
fn the_ends_are_plus_and_minus_127_and_larger_values_stay_there() {
    for value in [127.0_f32, 127.4, 127.5, 128.0, 300.0, 1e9, 3.0e38, f32::MAX, f32::INFINITY] {
        assert_eq!(rounded(value), 127, "{value}");
        assert_eq!(rounded(-value), -127, "-{value}");
    }
    assert_eq!(rounded(126.5), 127);
    assert_eq!(rounded(126.4), 126);
}

#[test]
fn rounding_agrees_with_a_model_over_every_eighth_in_range() {
    for whole in 0..=300 {
        for eighths in 0..8 {
            let value = exact(whole, eighths);
            let magnitude = whole + i32::from(eighths >= 4);
            let expected = i8::try_from(magnitude.min(127)).unwrap_or(i8::MAX);
            assert_eq!(rounded(value), expected, "{value}");
            assert_eq!(rounded(-value), -expected, "-{value}");
        }
    }
}

#[test]
fn what_is_not_a_number_rounds_to_zero() {
    assert_eq!(rounded(f32::NAN), 0);
    assert_eq!(rounded(-f32::NAN), 0);
}

#[test]
fn a_vector_is_of_unit_length_within_two_hundredths_of_its_square() {
    for (vector, whole) in [
        (vec![0.6_f32, 0.8], true),
        (vec![1.0], true),
        (vec![1.0, 0.125], true),
        (vec![0.992_187_5], true),
        (vec![1.0, 0.1875], false),
        (vec![0.984_375], false),
        (vec![-1.0], true),
        (vec![0.0; 4], false),
        (vec![2.0], false),
        (Vec::new(), false),
        (vec![f32::NAN], false),
    ] {
        assert_eq!(unit(&vector), whole, "{vector:?}");
    }
}

#[test]
fn a_count_becomes_the_nearest_real_number_across_both_halves_of_its_bits() {
    let counts = [0, 1, 4_294_967_295, 4_294_967_296, 4_294_967_297, (1 << 53) - 1, (1 << 53) + 1, u64::MAX];
    let wanted = [
        0.0,
        1.0,
        4_294_967_295.0,
        4_294_967_296.0,
        4_294_967_297.0,
        9_007_199_254_740_991.0,
        9_007_199_254_740_992.0,
        18_446_744_073_709_551_616.0,
    ];
    assert_eq!(counts.map(real), wanted);
}

#[test]
fn a_real_number_loses_its_part_below_one_toward_zero() {
    let cases = [
        (0.0, 0),
        (-0.0, 0),
        (0.999, 0),
        (-0.999, 0),
        (f64::MIN_POSITIVE, 0),
        (1.0, 1),
        (1.999, 1),
        (-1.5, -1),
        (-7.0, -7),
        (4_294_967_296.75, 4_294_967_296),
        (-4_503_599_627_370_495.5, -4_503_599_627_370_495),
        (9_007_199_254_740_991.0, 9_007_199_254_740_991),
    ];
    for (value, wanted) in cases {
        assert_eq!(whole(value), wanted, "{value}");
    }
}
