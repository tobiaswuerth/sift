use sift_index::probe::reach;
use sift_testkit::seeded::Seeded;

const DRAWN: usize = 4_000;
const BOUNDS: [u64; 4] = [200_000, 2_000_000, 30_000_000, 1 << 40];

fn unfiltered<const N: usize>(rows: [u64; N]) -> [u64; N] {
    rows.map(|rows| reach(rows, rows))
}

#[test]
fn a_store_of_a_measured_size_reads_its_entries_and_a_row_less_or_more_stays_on_the_line() {
    let small = unfiltered([89_999, 90_000, 90_001]);
    let middle = unfiltered([925_999, 926_000, 926_001]);
    let large = unfiltered([12_399_999, 12_400_000, 12_400_001]);
    assert_eq!(small, [20_000, 20_000, 20_000]);
    assert_eq!(middle, [99_999, 100_000, 100_000]);
    assert_eq!(large, [599_999, 600_000, 600_000]);
}

#[test]
fn the_entries_stay_at_the_fewest_below_the_first_size_and_lie_on_a_straight_line_between_two() {
    assert_eq!(unfiltered([0, 1, 249_000, 1_090_000]), [20_000, 20_000, 35_215, 107_146]);
}

#[test]
fn past_the_largest_measured_size_the_entries_go_on_by_the_last_slope() {
    assert_eq!(unfiltered([12_600_000, 135_000_000]), [608_715, 5_942_513]);
}

#[test]
fn the_most_rows_there_can_be_neither_overflow_nor_read_fewer_than_one_row_less() {
    let most = u64::MAX / 11_474_000 + 100_000;
    assert_eq!(unfiltered([u64::MAX - 1, u64::MAX]), [most, most]);
}

struct Drawn {
    fewer: u64,
    more: u64,
}

fn drawn(seeded: &mut Seeded) -> impl Iterator<Item = Drawn> {
    BOUNDS.into_iter().cycle().take(DRAWN).map(|bound| {
        let fewer = seeded.below(bound);
        let more = fewer.saturating_add(seeded.below(bound));
        Drawn { fewer, more }
    })
}

#[test]
fn a_larger_store_never_reads_fewer_entries_than_a_smaller_one() {
    let mut seeded = Seeded::new(71);
    let fallen: Vec<[u64; 2]> = drawn(&mut seeded)
        .filter(|Drawn { fewer, more }| reach(*fewer, *fewer) > reach(*more, *more))
        .map(|Drawn { fewer, more }| [fewer, more])
        .collect();
    assert_eq!(fallen, Vec::<[u64; 2]>::new());
}

#[test]
fn a_larger_store_never_reads_fewer_entries_while_the_same_share_of_its_rows_passes() {
    let (mut shares, mut sizes) = (Seeded::new(73), Seeded::new(79));
    let mut fallen = Vec::new();
    for Drawn { fewer, more } in drawn(&mut sizes) {
        let share = shares.below(1_000).saturating_add(1);
        let [fewer, more] = [fewer, more].map(|rows| (rows / share).saturating_add(1));
        let read = |passing: u64| reach(passing.saturating_mul(share), passing);
        if read(fewer) > read(more) {
            fallen.push([share, fewer, more]);
        }
    }
    assert_eq!(fallen, Vec::<[u64; 3]>::new());
}

#[test]
fn a_filter_reads_on_from_the_entries_the_rows_ask_for() {
    let small = [reach(90_000, 72_000), reach(90_000, 45_000), reach(90_000, 0)];
    let between = [reach(249_000, 124_500), reach(249_000, 62_250)];
    let large = [reach(12_600_000, 126_000), reach(12_600_000, 0)];
    assert_eq!(small, [20_000, 32_000, 20_000]);
    assert_eq!(between, [35_215, 64_000]);
    assert_eq!(large, [1_600_000, 608_715]);
}
