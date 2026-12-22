use std::time::Duration;

use sift_core::rows::RowSet;
use sift_core::time::spanned;

#[test]
fn a_span_is_told_in_the_largest_unit_that_states_it_exactly() {
    let cases = [
        (0, "0 ms"),
        (7, "7 ms"),
        (999, "999 ms"),
        (1_000, "1 s"),
        (1_500, "1500 ms"),
        (15_000, "15 s"),
        (60_000, "1 min"),
        (90_000, "90 s"),
        (600_000, "10 min"),
    ];
    for (millis, told) in cases {
        assert_eq!(spanned(Duration::from_millis(millis)), told);
    }
}

#[test]
fn a_row_set_counts_its_rows_below_a_row() {
    let mut set = RowSet::empty(130);
    for row in [1, 64, 70] {
        set.insert(row);
    }
    let below: Vec<u32> = [0, 1, 2, 64, 65, 71, 128, 130, 1_000].iter().map(|row| set.below(*row)).collect();
    assert_eq!(below, [0, 0, 1, 1, 2, 3, 3, 3, 3]);
}
