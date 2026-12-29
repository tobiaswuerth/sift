use std::cell::Cell;
use std::cmp::Ordering;

use sift_sched::assorted::Assorted;
use sift_testkit::seeded::Seeded;

const LONG_QUEUE: u64 = 1 << 15;
const LEASED: usize = 8;
const MOST_LOOKS: usize = 1 << 11;
const CASES: u64 = 200;
const WORKED: u64 = 60;

#[derive(Clone, Copy)]
struct Watched<'a> {
    weight: u64,
    looks: &'a Cell<usize>,
}

impl Watched<'_> {
    fn look(self) -> u64 {
        self.looks.set(self.looks.get().saturating_add(1));
        self.weight
    }
}

impl From<Watched<'_>> for u64 {
    fn from(watched: Watched<'_>) -> Self {
        watched.look()
    }
}

impl PartialEq for Watched<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Watched<'_> {}

impl PartialOrd for Watched<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Watched<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.look().cmp(&other.weight)
    }
}

#[test]
fn taking_a_few_units_from_a_long_queue_looks_at_few_weights() {
    let looks = Cell::new(0);
    let mut seeded = Seeded::new(63);
    let mut queue = Assorted::default();
    (0..LONG_QUEUE).for_each(|unit| queue.add(Watched { weight: seeded.below(512), looks: &looks }, unit));
    looks.set(0);
    let taken = queue.take(|taken, _| taken.len() < LEASED);
    assert_eq!((taken.len(), taken.first()), (LEASED, Some(&0)));
    assert!(looks.get() <= MOST_LOOKS, "{} looks to take {LEASED} of {LONG_QUEUE} units", looks.get());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Piece {
    number: u64,
    weight: u64,
}

#[derive(Default)]
struct Plain(Vec<Piece>);

impl Plain {
    fn take(&mut self, fits: impl Fn(&[Piece], &Piece) -> bool) -> Vec<Piece> {
        let anchor = self.0.first().map_or(0, |piece| piece.weight);
        let mut order = self.0.clone();
        order.sort_by_key(|piece| piece.weight.abs_diff(anchor));
        let mut taken: Vec<Piece> = Vec::new();
        for piece in order {
            if !taken.is_empty() && !fits(&taken, &piece) {
                break;
            }
            taken.push(piece);
        }
        self.0.retain(|piece| !taken.contains(piece));
        taken
    }
}

#[test]
fn what_is_taken_is_the_oldest_and_then_the_nearest_in_weight_and_of_those_the_older_first() {
    for case in 0..CASES {
        let mut seeded = Seeded::new(case);
        let (mut queue, mut plain) = (Assorted::default(), Plain::default());
        let heaviest = 1 + seeded.below(40);
        for number in 0..WORKED {
            if seeded.below(3) > 0 {
                let piece = Piece { number, weight: seeded.below(heaviest) };
                queue.add(piece.weight, piece);
                plain.0.push(piece);
                continue;
            }
            let (most, refused) = (usize::try_from(seeded.below(6)).unwrap_or(0), seeded.below(heaviest));
            let fits = |taken: &[Piece], next: &Piece| taken.len() < most && next.weight != refused;
            let taken = queue.take(fits);
            assert_eq!(taken, plain.take(fits), "case {case}, step {number}");
            assert_eq!(queue.is_empty(), plain.0.is_empty(), "case {case}, step {number}");
            if seeded.below(8) == 0 {
                queue.clear();
                plain.0.clear();
            }
            if seeded.below(2) == 0 {
                taken.iter().rev().for_each(|piece| queue.put_back(piece.weight, *piece));
                plain.0.splice(0..0, taken);
            }
        }
        let (mut left, mut expected) = (queue.take(|_, _| true), plain.0);
        left.sort_by_key(|piece| piece.number);
        expected.sort_by_key(|piece| piece.number);
        assert_eq!((left, queue.is_empty()), (expected, true), "case {case}");
    }
}
