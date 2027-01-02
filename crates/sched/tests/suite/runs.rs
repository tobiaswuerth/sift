use std::time::Duration;

use sift_core::time::Moment;
use sift_sched::assorted::{AlikeRuns, Assorted};
use sift_testkit::seeded::Seeded;

const SPAN: Duration = Duration::from_millis(100);
const STEP: Duration = Duration::from_millis(40);
const RUNG: u64 = 10;
const CASES: u64 = 200;
const WORKED: u64 = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Piece {
    number: u64,
    weight: u64,
}

const fn rung(weight: u64) -> u64 {
    weight.div_ceil(RUNG).saturating_mul(RUNG)
}

const ALIKE: AlikeRuns<'static> = AlikeRuns { alike: &rung, span: SPAN };

fn full_at(most: usize) -> impl Fn(&[Piece], &Piece) -> bool {
    move |taken, _| taken.len() < most
}

fn queued(weights: &[u64]) -> Assorted<u64, Piece> {
    let mut queue = Assorted::default();
    for (number, weight) in (0..).zip(weights) {
        queue.add(*weight, Piece { number, weight: *weight });
    }
    queue
}

fn numbers(taken: &[Piece]) -> Vec<u64> {
    taken.iter().map(|piece| piece.number).collect()
}

fn after(steps: u32) -> Moment {
    Moment::default().after(STEP.saturating_mul(steps))
}

#[test]
fn calls_keep_to_one_length_for_the_span_of_a_run_and_then_go_back_to_the_oldest_unit() {
    let mut queue = queued(&[5, 15, 6, 16, 7, 17, 8, 18, 9, 19, 4, 14, 3, 13]);
    let taken: Vec<Vec<u64>> =
        (0..6).map(|step| numbers(&queue.take_in_runs(full_at(2), &ALIKE, after(step)))).collect();
    assert_eq!(taken, [vec![0, 2], vec![4, 6], vec![8, 10], vec![1, 3], vec![5, 7], vec![9, 11]]);
}

#[test]
fn a_run_is_over_once_its_whole_span_has_passed() {
    let mut queue = queued(&[5, 15, 6, 16, 7, 17]);
    assert_eq!(numbers(&queue.take_in_runs(full_at(2), &ALIKE, after(0))), [0, 2]);
    queue.add(8, Piece { number: 6, weight: 8 });
    assert_eq!(numbers(&queue.take_in_runs(full_at(2), &ALIKE, Moment::default().after(SPAN))), [1, 3]);
}

#[test]
fn a_later_run_is_measured_from_its_own_begin() {
    let mut queue = queued(&[5, 15, 6, 16, 17, 18]);
    assert_eq!(numbers(&queue.take_in_runs(full_at(2), &ALIKE, after(0))), [0, 2]);
    assert_eq!(numbers(&queue.take_in_runs(full_at(2), &ALIKE, after(3))), [1, 3]);
    queue.put_back(8, Piece { number: 9, weight: 8 });
    queue.put_back(7, Piece { number: 8, weight: 7 });
    assert_eq!(numbers(&queue.take_in_runs(full_at(2), &ALIKE, after(4))), [4, 5]);
    assert_eq!(numbers(&queue.take_in_runs(full_at(2), &ALIKE, after(5))), [8, 9]);
}

#[test]
fn a_run_ends_before_its_span_is_over_once_no_full_call_of_its_length_waits() {
    let mut queue = queued(&[5, 15, 6, 16, 7, 17]);
    let taken: Vec<Vec<u64>> = (0..2).map(|_| numbers(&queue.take_in_runs(full_at(2), &ALIKE, after(0)))).collect();
    assert_eq!(taken, [vec![0, 2], vec![1, 3]]);
}

#[test]
fn where_no_full_call_of_the_oldest_units_length_waits_it_goes_with_the_nearest_as_outside_a_run() {
    let mut queue = queued(&[5, 31, 16, 32, 33]);
    assert_eq!(numbers(&queue.take_in_runs(full_at(3), &ALIKE, after(0))), [0, 2, 1]);
    assert_eq!(numbers(&queue.take_in_runs(full_at(3), &ALIKE, after(0))), [3, 4]);
    assert_eq!(queue.take_in_runs(full_at(3), &ALIKE, after(0)), []);
}

#[test]
fn a_unit_that_goes_alone_is_a_full_call_of_its_own() {
    let mut queue = queued(&[35, 5, 36, 6]);
    let heavy = |taken: &[Piece], next: &Piece| {
        let heaviest = taken.iter().map(|piece| piece.weight).max().unwrap_or(0).max(next.weight);
        heaviest < 30 && taken.len() < 2
    };
    let taken: Vec<Vec<u64>> = (0..3).map(|_| numbers(&queue.take_in_runs(heavy, &ALIKE, after(0)))).collect();
    assert_eq!(taken, [vec![0], vec![2], vec![1, 3]]);
}

#[test]
fn a_queue_that_was_cleared_begins_a_new_run_at_its_oldest_unit() {
    let mut queue = queued(&[5, 6, 7, 8]);
    assert_eq!(numbers(&queue.take_in_runs(full_at(2), &ALIKE, after(0))), [0, 1]);
    queue.clear();
    for piece in [Piece { number: 10, weight: 25 }, Piece { number: 11, weight: 5 }, Piece { number: 12, weight: 26 }] {
        queue.add(piece.weight, piece);
    }
    queue.add(6, Piece { number: 13, weight: 6 });
    assert_eq!(numbers(&queue.take_in_runs(full_at(2), &ALIKE, after(0))), [10, 12]);
}

#[test]
fn nothing_is_left_out_and_units_of_one_length_leave_oldest_first_and_no_unit_is_passed_by_longer_than_a_run() {
    for case in 0..CASES {
        let (mut seeded, mut queue) = (Seeded::new(case), Assorted::default());
        let (mut waiting, mut now, mut passed_by) = (Vec::<Piece>::new(), Moment::default(), Duration::ZERO);
        let most = usize::try_from(seeded.below(4)).unwrap_or(0).saturating_add(1);
        for number in 0..WORKED {
            let fed = Piece { number, weight: seeded.below(45) };
            queue.add(fed.weight, fed);
            waiting.push(fed);
            if seeded.below(3) > 0 {
                continue;
            }
            let taken = queue.take_in_runs(full_at(most), &ALIKE, now);
            for piece in &taken {
                let older = |other: &&Piece| other.weight == piece.weight && other.number < piece.number;
                assert!(waiting.iter().filter(older).all(|other| taken.contains(other)), "case {case}, step {number}");
            }
            assert!(!taken.is_empty() && taken.len() <= most, "case {case}, step {number}");
            let oldest = waiting.first().is_some_and(|piece| taken.contains(piece));
            waiting.retain(|piece| !taken.contains(piece));
            passed_by = if oldest { Duration::ZERO } else { passed_by.saturating_add(STEP) };
            assert!(passed_by <= SPAN.saturating_add(STEP), "case {case}, step {number}: {passed_by:?}");
            now = now.after(STEP);
        }
        let mut left: Vec<u64> = Vec::new();
        while !queue.is_empty() {
            left.extend(numbers(&queue.take_in_runs(full_at(most), &ALIKE, now)));
        }
        left.sort_unstable();
        assert_eq!(left, numbers(&waiting), "case {case}");
    }
}
