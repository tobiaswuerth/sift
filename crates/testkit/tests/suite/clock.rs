use std::time::Duration;

use sift_core::time::{Clock, Moment};
use sift_testkit::clock::{Counting, Together, until_within};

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

#[test]
fn a_shared_clock_moves_only_when_all_who_work_by_it_rest() {
    let (span, began) = (Duration::from_secs(5), Moment::default());
    let clock = Together::of(2);
    clock.rest(span);
    assert_eq!((clock.now(), clock.rests()), (began, 1));
    clock.leave();
    clock.rest(span);
    assert_eq!((clock.now(), clock.rests()), (began.after(span), 2));
}

#[test]
fn a_wait_for_what_never_holds_ends_with_what_it_says_once_its_time_is_over() {
    let waiting = std::thread::spawn(|| until_within(Duration::from_millis(5), || false));
    let payload = waiting.join().err().and_then(|payload| payload.downcast_ref::<&str>().copied());
    assert_eq!(payload, Some("what the test waits for did not come to hold in time"));
}
