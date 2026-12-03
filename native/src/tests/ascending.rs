use std::cell::Cell;
use std::cmp::Ordering;

use crate::ascending::{found_in, partition_from};
use crate::tests::support::Draws;

const LONG: usize = 1 << 14;
const GAP_BITS: usize = 8;
const GAP: usize = 1 << GAP_BITS;
const STEPS_EACH: usize = 3;
const LENGTHS: [usize; 3] = [4, 70, 700];
const LISTS: usize = 2000;
const PROBES: usize = 30;

struct Probed<'a> {
    key: usize,
    probes: &'a Cell<usize>,
}

impl PartialEq for Probed<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.probes.set(self.probes.get() + 1);
        self.key == other.key
    }
}

impl Eq for Probed<'_> {}

impl PartialOrd for Probed<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Probed<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.probes.set(self.probes.get() + 1);
        self.key.cmp(&other.key)
    }
}

fn probed(keys: impl Iterator<Item = usize>, probes: &Cell<usize>) -> Vec<Probed<'_>> {
    keys.map(|key| Probed { key, probes }).collect()
}

fn probes_to_look_up(keys: impl Iterator<Item = usize>, sorted: impl Iterator<Item = usize>) -> (usize, usize) {
    let probes = Cell::new(0);
    let (keys, sorted) = (probed(keys, &probes), probed(sorted, &probes));
    let mut found = found_in(&sorted);
    let held = keys.iter().filter(|key| found(key).is_some()).count();
    (held, probes.get())
}

fn spread(len: usize) -> Vec<usize> {
    (0..len).map(|at| at / 3 * 4 + at % 3 / 2).collect()
}

#[test]
fn looking_up_the_keys_of_a_list_in_one_as_long_takes_steps_in_proportion_to_both() {
    let most = STEPS_EACH * 2 * LONG;
    let (held, probes) = probes_to_look_up(0..LONG, 0..LONG);
    assert_eq!(held, LONG);
    assert!(probes <= most, "{probes} steps, more than {most}");
    let odd = (0..LONG).map(|at| 2 * at + 1);
    let (held, probes) = probes_to_look_up(odd, (0..LONG).map(|at| 2 * at));
    assert_eq!(held, 0);
    assert!(probes <= most, "{probes} steps, more than {most}");
}

#[test]
fn looking_up_few_keys_in_a_long_list_takes_steps_in_proportion_to_the_logarithm_of_their_gaps() {
    let keys = LONG / GAP;
    let (held, probes) = probes_to_look_up((0..keys).map(|at| at * GAP + 1), 0..LONG);
    assert_eq!(held, keys);
    let most = keys * (2 * GAP_BITS + 4);
    assert!(probes <= most, "{probes} steps, more than {most}");
}

#[test]
fn a_key_is_found_where_a_binary_search_finds_it_and_found_again_when_asked_twice() {
    for len in 0..40 {
        let sorted = spread(len);
        let mut found = found_in(&sorted);
        for key in 0..sorted.last().map_or(2, |last| last + 2) {
            let sought = sorted
                .binary_search(&key)
                .ok()
                .map(|_| sorted.partition_point(|&held| held < key));
            assert_eq!(found(&key), sought);
            assert_eq!(found(&key), sought);
        }
    }
}

#[test]
fn a_partition_from_a_place_is_where_a_binary_search_of_the_rest_puts_it_and_the_end_past_it() {
    for len in 0..40 {
        let sorted = spread(len);
        for from in 0..=len + 1 {
            for key in 0..sorted.last().map_or(2, |last| last + 2) {
                let rest = sorted.get(from..).unwrap_or_default();
                let sought = from.min(len) + rest.partition_point(|&held| held < key);
                assert_eq!(partition_from(&sorted, from, |&held| held < key), sought);
            }
        }
    }
}

fn value(draws: &mut Draws, wide: bool) -> i64 {
    if !wide {
        return i64::try_from(draws.below(50)).unwrap_or(0) - 10;
    }
    match draws.below(5) {
        0 => i64::MIN,
        1 => i64::MAX,
        2 => i64::MIN + 1,
        3 => i64::MAX - 1,
        _ => i64::from_ne_bytes(draws.drawn().to_ne_bytes()),
    }
}

fn drawn_list(draws: &mut Draws) -> Vec<i64> {
    let most = LENGTHS[draws.below(LENGTHS.len())];
    let (len, wide) = (draws.below(most), draws.below(3) == 0);
    let mut held: Vec<i64> = (0..len).map(|_| value(draws, wide)).collect();
    held.sort_unstable();
    held
}

fn start(draws: &mut Draws, len: usize) -> usize {
    match draws.below(5) {
        0 => usize::MAX,
        1 => len + draws.below(5),
        _ => draws.below(len + 1),
    }
}

fn key_of(draws: &mut Draws, sorted: &[i64]) -> i64 {
    if !sorted.is_empty() && draws.below(2) == 0 {
        return sorted[draws.below(sorted.len())];
    }
    let wide = draws.below(2) == 0;
    value(draws, wide)
}

#[test]
fn a_partition_from_any_start_over_lists_with_repeats_and_extremes_is_where_a_search_of_the_rest_puts_it() {
    let mut draws = Draws(3);
    for _ in 0..LISTS {
        let sorted = drawn_list(&mut draws);
        for _ in 0..PROBES {
            let (from, key) = (start(&mut draws, sorted.len()), key_of(&mut draws, &sorted));
            let (rest, low) = (sorted.get(from..).unwrap_or_default(), from.min(sorted.len()));
            let below = low + rest.partition_point(|&held| held < key);
            assert_eq!(partition_from(&sorted, from, |&held| held < key), below);
            let upto = low + rest.partition_point(|&held| held <= key);
            assert_eq!(partition_from(&sorted, from, |&held| held <= key), upto);
        }
    }
}

#[test]
fn keys_in_any_order_are_found_only_at_or_after_where_the_last_one_was_sought() {
    let mut draws = Draws(5);
    for _ in 0..LISTS {
        let sorted = drawn_list(&mut draws);
        let mut found = found_in(&sorted);
        let mut at = 0usize;
        for _ in 0..draws.below(LENGTHS[1]) {
            let key = key_of(&mut draws, &sorted);
            at += sorted[at..].partition_point(|&held| held < key);
            assert_eq!(found(&key), (sorted.get(at) == Some(&key)).then_some(at));
        }
    }
}
