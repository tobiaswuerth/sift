use sift_core::score::impact;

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
