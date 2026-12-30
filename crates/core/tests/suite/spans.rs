use std::time::Duration;

use sift_core::rows::{RowSet, absent, occupied, overlapping};
use sift_core::time::{millis, spanned};
use sift_testkit::seeded::Seeded;

const RANDOM_SPANS: usize = 2_000;
const HELD_SPANS: [[u32; 2]; 13] = [
    [0, 6],
    [6, 64],
    [64, 65],
    [65, 191],
    [191, 192],
    [0, 300],
    [192, 256],
    [192, 257],
    [257, 300],
    [250, 1_000],
    [300, 1_000],
    [5, 5],
    [70, 10],
];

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

#[test]
fn a_row_set_says_whether_it_holds_a_row_within_a_span_also_across_its_words_and_past_its_end() {
    let mut set = RowSet::empty(300);
    for row in [5, 64, 191, 256] {
        set.insert(row);
    }
    let held: Vec<bool> = HELD_SPANS.iter().map(|[first, end]| occupied(&set, *first..*end)).collect();
    assert_eq!(held, [true, false, true, false, true, true, false, true, false, true, false, false, false]);
}

#[test]
fn a_row_set_holds_a_row_within_a_span_exactly_when_one_of_the_span_s_rows_is_in_it() {
    let mut seeded = Seeded::new(41);
    for _ in 0..RANDOM_SPANS {
        let rows = u32::try_from(seeded.below(400)).unwrap_or(0);
        let mut set = RowSet::empty(rows);
        (0..rows).filter(|_| seeded.below(40) == 0).for_each(|row| set.insert(row));
        let first = u32::try_from(seeded.below(450)).unwrap_or(0);
        let span = first..first.saturating_add(u32::try_from(seeded.below(200)).unwrap_or(0));
        assert_eq!(occupied(&set, span.clone()), span.clone().any(|row| set.contains(row)), "{span:?} of {rows}");
    }
}

#[test]
fn the_rows_a_set_lacks_come_in_order_across_its_words_and_end_at_its_size() {
    let lacking = [0, 63, 64, 65, 127, 128, 129];
    let mut set = RowSet::empty(130);
    for row in (0..130).filter(|row| !lacking.contains(row)) {
        set.insert(row);
    }
    assert_eq!(absent(&set).collect::<Vec<u32>>(), lacking);
    assert_eq!(absent(&RowSet::empty(3)).collect::<Vec<u32>>(), [0, 1, 2]);
    assert_eq!(absent(&RowSet::empty(0)).count(), 0);
    let mut full = RowSet::empty(64);
    for row in 0..64 {
        full.insert(row);
    }
    assert_eq!(absent(&full).count(), 0);
}

#[test]
fn a_span_is_counted_in_whole_milliseconds_up_to_the_largest_number() {
    assert_eq!(millis(Duration::from_micros(1_999)), 1);
    assert_eq!(millis(Duration::from_secs(90)), 90_000);
    assert_eq!(millis(Duration::MAX), u64::MAX);
}

#[test]
fn two_row_sets_overlap_only_where_both_hold_the_same_row() {
    let set = |rows: &[u32]| {
        let mut set = RowSet::empty(130);
        for row in rows {
            set.insert(*row);
        }
        set
    };
    assert!(overlapping(&set(&[3, 129]), &set(&[4, 129])));
    assert!(overlapping(&set(&[0]), &set(&[0, 64])));
    assert!(!overlapping(&set(&[1, 65]), &set(&[2, 66, 129])));
    assert!(!overlapping(&set(&[1]), &set(&[65])));
    assert!(!overlapping(&set(&[]), &set(&[])));
}
