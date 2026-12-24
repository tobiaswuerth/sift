use sift_core::num::{rounded, unit};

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
