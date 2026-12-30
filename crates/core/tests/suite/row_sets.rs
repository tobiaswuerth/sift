use std::ops::Range;

use sift_core::rows::{RowSet, common, complement, counted};
use sift_testkit::seeded::Seeded;

const SIZES: [u32; 10] = [0, 1, 63, 64, 65, 127, 128, 129, 130, 300];
const ENDS: [u32; 12] = [0, 1, 5, 63, 64, 65, 127, 128, 129, 192, 300, 1_000];
const DRAWS: u64 = 20;

fn set_of(rows: u32, holds: impl Fn(u32) -> bool) -> RowSet {
    let mut set = RowSet::empty(rows);
    (0..rows).filter(|row| holds(*row)).for_each(|row| set.insert(row));
    set
}

fn drawn(seeded: &mut Seeded, rows: u32) -> RowSet {
    let odds = seeded.below(3).saturating_add(1);
    let mut set = RowSet::empty(rows);
    (0..rows).filter(|_| seeded.below(odds) == 0).for_each(|row| set.insert(row));
    set
}

#[test]
fn the_complement_of_a_row_set_holds_every_row_within_its_size_that_the_set_lacks_and_no_other() {
    let mut seeded = Seeded::new(7_811);
    for rows in SIZES {
        for _ in 0..DRAWS {
            let set = drawn(&mut seeded, rows);
            let lacked = set_of(rows, |row| !set.contains(row));
            assert_eq!(complement(&set), lacked, "{rows}");
            assert_eq!(complement(&set).count(), rows - set.count(), "{rows}");
        }
    }
}

#[test]
fn the_common_rows_of_two_sets_are_those_both_hold_within_the_smaller_size() {
    let mut seeded = Seeded::new(7_812);
    for rows in SIZES {
        for more in SIZES {
            let (one, other) = (drawn(&mut seeded, rows), drawn(&mut seeded, more));
            let both = set_of(rows.min(more), |row| one.contains(row) && other.contains(row));
            assert_eq!(common(&one, &other), both, "{rows} and {more}");
        }
    }
}

#[test]
fn a_row_set_counts_the_rows_of_any_range_as_one_that_asks_for_each_row_would() {
    let mut seeded = Seeded::new(7_813);
    for rows in SIZES {
        let set = drawn(&mut seeded, rows);
        for first in ENDS {
            for end in ENDS {
                let span: Range<u32> = first..end;
                let held = span.clone().filter(|row| set.contains(*row)).count();
                assert_eq!(usize::try_from(counted(&set, span.clone())), Ok(held), "{span:?} of {rows}");
            }
        }
    }
}

#[test]
fn a_range_inside_one_word_past_the_end_or_empty_is_counted_to_its_edges() {
    let set = set_of(130, |row| row != 70);
    let cases = [(5, 5, 0), (70, 10, 0), (65, 75, 9), (64, 128, 63), (128, 1_000, 2), (130, 200, 0), (500, 600, 0)];
    for (first, end, held) in cases {
        assert_eq!(counted(&set, first..end), held, "{first}..{end}");
    }
}
