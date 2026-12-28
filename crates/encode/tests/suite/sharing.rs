use sift_encode::sharing::{LinkOffer, Uptake, bulk_taker, search_taker};

const fn timed(outstanding: u64, each: f64) -> LinkOffer {
    LinkOffer { taking: Uptake::Room, stands: true, outstanding, each: Some(each) }
}

const fn full(outstanding: u64, each: f64) -> LinkOffer {
    LinkOffer { taking: Uptake::Full, ..timed(outstanding, each) }
}

const UNMEASURED: LinkOffer = LinkOffer { taking: Uptake::Room, stands: true, outstanding: 0, each: None };
const COLD: LinkOffer = LinkOffer { taking: Uptake::Room, stands: false, outstanding: 0, each: None };
const BUSY: LinkOffer = LinkOffer { taking: Uptake::Full, ..COLD };

#[test]
fn a_batch_tries_the_first_unmeasured_agent_with_room() {
    let offers = [timed(0, 0.001), BUSY, COLD, UNMEASURED];
    assert_eq!(bulk_taker(&offers, 8, 0), Some(2));
}

#[test]
fn a_batch_goes_to_the_agent_that_would_end_it_first() {
    let offers = [timed(20, 1.0), timed(0, 2.0), timed(0, 3.0)];
    assert_eq!(bulk_taker(&offers, 8, 0), Some(1));
}

#[test]
fn a_batch_waits_for_a_faster_agent_that_has_no_room() {
    let offers = [full(0, 1.0), timed(0, 10.0)];
    assert_eq!(bulk_taker(&offers, 8, 0), None);
}

#[test]
fn a_slower_agent_takes_a_batch_when_it_ends_it_no_later_than_the_fastest_ends_all_that_waits() {
    let offers = [full(0, 1.0), timed(0, 10.0)];
    assert_eq!(bulk_taker(&offers, 8, 71), None);
    assert_eq!(bulk_taker(&offers, 8, 72), Some(1));
}

#[test]
fn a_batch_has_no_taker_without_room_or_agents() {
    assert_eq!(bulk_taker(&[], 1, 0), None);
    assert_eq!(bulk_taker(&[full(0, 1.0), BUSY], 1, 0), None);
}

#[test]
fn a_backlog_beyond_counting_does_not_overflow() {
    assert_eq!(bulk_taker(&[timed(u64::MAX, 1.0)], u64::MAX, u64::MAX), Some(0));
}

#[test]
fn a_search_goes_where_the_model_stands_then_where_it_ends_first() {
    let cold = LinkOffer { stands: false, ..timed(0, 1.0) };
    let (slow, soon) = (full(100, 1.0), full(2, 1.0));
    assert_eq!(search_taker(&[cold, slow, soon], 1), Some(2));
    assert_eq!(search_taker(&[cold, UNMEASURED, slow], 1), Some(2));
    assert_eq!(search_taker(&[cold, UNMEASURED], 1), Some(1));
    assert_eq!(search_taker(&[soon, soon], 1), Some(0));
    assert_eq!(search_taker(&[cold], 1), Some(0));
    assert_eq!(search_taker(&[], 1), None);
}

#[test]
fn an_agent_that_cannot_load_the_model_takes_nothing_and_sets_no_pace() {
    let unable = |offer: LinkOffer| LinkOffer { taking: Uptake::Unable, ..offer };
    assert_eq!(bulk_taker(&[unable(timed(0, 1.0)), timed(0, 10.0)], 8, 0), Some(1));
    assert_eq!(bulk_taker(&[unable(UNMEASURED), UNMEASURED], 8, 0), Some(1));
    assert_eq!(bulk_taker(&[unable(timed(0, 1.0))], 8, 0), None);
    assert_eq!(search_taker(&[unable(timed(0, 1.0)), COLD], 1), Some(1));
    assert_eq!(search_taker(&[unable(timed(0, 1.0)), unable(COLD)], 1), None);
}
