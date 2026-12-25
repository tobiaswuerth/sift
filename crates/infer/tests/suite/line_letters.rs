use sift_infer::lines::letters::{LineAlphabet, LineFrames, LineRead, surest};
use sift_infer::lines::strips::LineStrip;
use sift_testkit::seeded::Seeded;

use crate::Tested;

const SIGNS: [&str; 7] = [" ", "a", "b", "\\alpha", "\\{", "1", "é"];

fn alphabet() -> LineAlphabet {
    LineAlphabet::new(SIGNS.map(str::to_owned).to_vec())
}

fn text(classes: &[i64]) -> String {
    let sure = vec![1.0; classes.len()];
    alphabet().read(classes.len().saturating_mul(4), &LineFrames { classes, sure: &sure }).text
}

#[test]
fn repeated_frames_are_one_sign_and_a_blank_between_makes_two() {
    assert_eq!(text(&[0, 3, 3, 3, 0, 0, 3, 4, 4, 0]), "aab");
    assert_eq!(text(&[8, 2, 8, 8, 0, 8]), "é éé");
    assert_eq!([text(&[]), text(&[0, 0])], ["", ""]);
}

#[test]
fn a_sign_the_vocabulary_lacks_writes_nothing() {
    assert_eq!(text(&[3, 1, 3, 1, 1, 4]), "aab");
    assert_eq!(text(&[3, 9, -1, i64::MIN, i64::MAX, 4]), "ab");
}

#[test]
fn a_command_and_a_letter_after_it_are_kept_apart() {
    assert_eq!(text(&[5, 0, 3, 3, 5, 5, 7, 5, 6, 3]), "\\alpha a\\alpha1\\alpha\\{a");
    assert_eq!(text(&[5, 8, 5, 0, 5, 1, 3]), "\\alpha é\\alpha\\alphaa");
}

#[test]
fn only_the_frames_under_the_strip_count_and_white_ends_are_cut() {
    let (classes, sure) = ([2, 3, 2, 4, 2, 3], [0.5, 1.0, 0.75, 0.25, 0.0, 1.0]);
    let read = |width: usize| alphabet().read(width, &LineFrames { classes: &classes, sure: &sure });
    let said = |text: &str, mean: f32| LineRead { text: text.to_owned(), sure: mean };
    assert_eq!([read(16), read(17)], [said("a b", 0.625), said("a b", 0.5)]);
    assert_eq!([read(13), read(12)], [said("a b", 0.625), said("a", 0.75)]);
    assert_eq!([read(0), read(24), read(400)], [said("", 0.0), said("a b a", 3.5 / 6.0), said("a b a", 3.5 / 6.0)]);
}

#[test]
fn of_two_readings_of_a_line_the_surer_stands_and_the_first_on_a_tie() {
    let strip = |line: usize| LineStrip { line, width: 0, bytes: Vec::new() };
    let read = |text: &str, sure: f32| LineRead { text: text.to_owned(), sure };
    let strips = [0, 0, 2, 2, 3, 3, 9].map(strip);
    let reads = [
        read("low", 0.4),
        read("high", 0.9),
        read("first", 0.5),
        read("second", 0.5),
        read("sure", 0.8),
        read("unsure", 0.7),
        read("nowhere", 1.0),
    ];
    assert_eq!(surest(4, &strips, reads.to_vec()), ["high", "", "first", "sure"]);
}

#[test]
fn a_line_written_out_in_frames_is_read_back() -> Tested {
    let mut seeded = Seeded::new(53);
    for _ in 0..200 {
        let drawn: Vec<u64> = (0..seeded.below(12)).map(|_| seeded.below(3)).collect();
        let mut classes = Vec::new();
        for sign in &drawn {
            let class = i64::try_from(*sign)?.saturating_add(2);
            classes.push(0);
            classes.extend((0..=seeded.below(3)).map(|_| class));
        }
        let wanted: String = drawn
            .iter()
            .map(|sign| [" ", "a", "b"].into_iter().nth(usize::try_from(*sign).unwrap_or(0)).unwrap_or(""))
            .collect();
        assert_eq!(text(&classes), wanted.trim());
    }
    Ok(())
}
