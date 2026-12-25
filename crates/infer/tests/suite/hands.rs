use sift_infer::hands::by_hands;
use sift_infer::line_reader::line_hands;
use sift_infer::session::Breakdown;
use sift_sched::pool::Lost;

use crate::Tested;

#[test]
fn work_by_several_hands_comes_back_whole_and_in_its_order() -> Tested {
    for count in [0_usize, 1, 2, 7, 40] {
        let items: Vec<usize> = (0..count).map(|item| item * 3).collect();
        for hands in 0..9 {
            let numbered = |first: usize, group: &[usize]| -> Vec<[usize; 2]> {
                (first..).zip(group).flat_map(|(place, item)| [[place, *item]; 2]).collect()
            };
            let wanted: Vec<[usize; 2]> = items.iter().enumerate().flat_map(|(at, item)| [[at, *item]; 2]).collect();
            assert_eq!(by_hands("test-hands", &items, hands, numbered)?, wanted, "{count} by {hands}");
        }
    }
    Ok(())
}

#[test]
fn a_hand_that_breaks_off_is_told_and_no_half_of_the_work_is_given() {
    let broken = by_hands("test-hands", &[1, 2, 3, 4], 2, |first, group: &[i32]| {
        assert_eq!(first, 0, "the second hand slipped");
        group.to_vec()
    });
    let said = match broken {
        Err(Breakdown::Unprepared(Lost::Broke(said))) => said,
        given => format!("{given:?}"),
    };
    assert!(said.contains("the second hand slipped"), "{said}");
}

#[test]
fn a_hand_more_is_taken_for_every_sixteen_lines_and_never_more_than_there_are() {
    let taken = [[0, 8], [1, 8], [16, 8], [17, 8], [231, 8], [231, 64], [231, 1]]
        .map(|[lines, hands]| line_hands(lines, hands));
    assert_eq!(taken, [1, 1, 1, 2, 8, 15, 1]);
}
