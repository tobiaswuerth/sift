use std::time::Duration;

use sift_core::time::{Clock, Moment};
use sift_testkit::clock::Counting;

#[test]
fn a_counting_clock_counts_reads_and_does_not_count_a_rest() {
    let clock = Counting::default();
    assert_eq!(clock.reads(), 0);
    assert_eq!(clock.now(), Moment::default());
    assert_eq!(clock.reads(), 1);
    clock.rest(Duration::from_secs(5));
    assert_eq!(clock.reads(), 1);
    assert_eq!(clock.now(), Moment::default());
    assert_eq!(clock.reads(), 2);
}
