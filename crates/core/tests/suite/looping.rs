use sift_core::looping::unlooped;
use sift_testkit::seeded::Seeded;

const ROW: &str = "| amber | 12 | 340 |\n";
const VERSE: &str = "the amber gate is closed at dusk and\nopened again when the river falls below the mark.\n";

#[test]
fn a_tail_that_repeats_beyond_what_a_page_holds_is_cut_to_one_copy() {
    let text = format!("# Report\n\n{}", VERSE.repeat(60));
    assert_eq!(unlooped(&text), Some(format!("# Report\n\n{VERSE}").as_str()));
}

#[test]
fn a_copy_that_was_cut_in_its_middle_goes_with_the_others() {
    let text = format!("Before it.\n{}the amber ga", VERSE.repeat(60));
    assert_eq!(unlooped(&text), Some(format!("Before it.\n{VERSE}").as_str()));
}

#[test]
fn equal_rows_of_a_table_are_a_loop_only_where_no_page_holds_as_many() {
    let table = |rows: usize| format!("| name | count | sum |\n{}", ROW.repeat(rows));
    assert_eq!((unlooped(&table(20)), unlooped(&ROW.repeat(99))), (None, None));
    assert_eq!((unlooped(&table(100)), unlooped(&ROW.repeat(100))), (Some(table(1).as_str()), Some(ROW)));
}

#[test]
fn a_run_without_a_line_end_is_a_loop_from_four_thousand_and_ninety_six_letters_on() {
    assert_eq!(unlooped(&".".repeat(4_095)), None);
    assert_eq!(unlooped(&".".repeat(4_096)), Some("."));
}

#[test]
fn a_long_copy_is_a_loop_at_the_fourth_time_and_not_at_the_third() {
    let mut seeded = Seeded::new(588);
    let copy = format!("{}\n", seeded.words(300));
    assert!(copy.len() > 1_366 && copy.len() < 2_048, "{}", copy.len());
    assert_eq!(unlooped(&copy.repeat(3)), None);
    assert_eq!(unlooped(&copy.repeat(4)), Some(copy.as_str()));
}

#[test]
fn a_loop_longer_than_the_part_that_is_looked_at_is_cut_whole() {
    let text = format!("Zürich, Grüße\n{}", "ein Fluß und ein Tor, ".repeat(9_000));
    assert_eq!(unlooped(&text), Some("Zürich, Grüße\nein Fluß und ein Tor, "));
}

#[test]
fn what_repeats_before_the_end_is_no_loop() {
    assert_eq!(unlooped(&format!("{}The end, which says something else.", VERSE.repeat(60))), None);
    assert_eq!(unlooped(""), None);
}

#[test]
fn whatever_repeats_what_stays_is_the_start_of_the_text_and_holds_all_that_came_before() {
    let mut seeded = Seeded::new(5_880);
    for round in 0..200 {
        let before = seeded.note(2);
        let words = seeded.below(40).saturating_add(1);
        let copy = format!("{} {round}\n", seeded.words(words));
        let text = format!("{before}{}", copy.repeat(120));
        let kept = unlooped(&text).unwrap_or_default();
        assert!(text.starts_with(kept), "round {round}");
        assert!(kept.len() <= before.len() + copy.len(), "round {round}: {} of {}", kept.len(), text.len());
        assert!(kept.starts_with(&before), "round {round}");
        assert_eq!(unlooped(&before), None, "round {round}");
    }
}

#[test]
fn of_a_copy_that_repeats_within_itself_the_shortest_one_stays() {
    let mut seeded = Seeded::new(5_881);
    for round in 0..300 {
        let letters = usize::try_from(seeded.below(24)).unwrap_or(0).saturating_add(1);
        let copy: String = (0..letters).map(|_| if seeded.below(2) == 0 { 'a' } else { 'b' }).collect();
        let shortest =
            (1..=letters).find(|part| copy.get(..*part).is_some_and(|part| copy.replace(part, "").is_empty()));
        assert_eq!(
            unlooped(&copy.repeat(5_000_usize.div_ceil(letters))),
            copy.get(..shortest.unwrap_or(letters)),
            "round {round}: {copy}"
        );
    }
}
