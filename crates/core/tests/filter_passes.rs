use std::cmp::Ordering;

use sift_core::filter::{Op, passes};
use sift_testkit::seeded::Seeded;

const OPS: [Op; 5] = [Op::Is, Op::Below, Op::AtMost, Op::Above, Op::AtLeast];

fn model(op: Op, order: Ordering) -> bool {
    match op {
        Op::Is => order == Ordering::Equal,
        Op::Below => order == Ordering::Less,
        Op::AtMost => order != Ordering::Greater,
        Op::Above => order == Ordering::Greater,
        Op::AtLeast => order != Ordering::Less,
    }
}

fn number(random: &mut Seeded) -> i64 {
    i64::try_from(random.below(2001)).unwrap_or(0) - 1000
}

fn day(random: &mut Seeded) -> Vec<u64> {
    vec![1990 + random.below(40), 1 + random.below(12), 1 + random.below(28)]
}

fn written(parts: &[u64], places: usize) -> String {
    let shown: Vec<String> = parts
        .iter()
        .take(places)
        .enumerate()
        .map(|(at, part)| if at == 0 { format!("{part:04}") } else { format!("{part:02}") })
        .collect();
    shown.join("-")
}

#[test]
fn whole_numbers_compare_as_numbers_not_as_text() {
    assert!(passes(Op::Above, "10", "9"));
    assert!(passes(Op::Below, "9", "10"));
    assert!(passes(Op::Is, "007", "7"));
    assert!(passes(Op::Is, "1.50", "1.5"));
    assert!(passes(Op::AtLeast, "-3", "-10"));
    assert!(!passes(Op::AtMost, "-3", "-10"));
}

#[test]
fn numbers_agree_with_a_model_for_every_operator() {
    let mut random = Seeded::new(41);
    for _ in 0..400 {
        let (held, wanted) = (number(&mut random), number(&mut random));
        for op in OPS {
            let expected = model(op, held.cmp(&wanted));
            assert_eq!(passes(op, &held.to_string(), &wanted.to_string()), expected, "{held} {op:?} {wanted}");
        }
    }
}

#[test]
fn dates_compare_at_the_precision_of_the_wanted_value() {
    assert!(passes(Op::Is, "2024-05-17", "2024"));
    assert!(passes(Op::Is, "2024-05-17", "2024-05"));
    assert!(!passes(Op::Is, "2024-05-17", "2024-06"));
    assert!(passes(Op::Above, "2024-05-17", "2023"));
    assert!(!passes(Op::Above, "2024-05-17", "2024"));
    assert!(passes(Op::AtMost, "2024-05-17", "2024"));
    assert!(passes(Op::Below, "2024-05-17", "2024-05-18"));
    assert!(passes(Op::AtLeast, "2024-05-17", "2024-05-17"));
}

#[test]
fn a_held_date_shorter_than_the_wanted_one_is_the_earlier() {
    assert!(passes(Op::Below, "2024-05", "2024-05-01"));
    assert!(!passes(Op::Is, "2024-05", "2024-05-01"));
    assert!(passes(Op::Below, "2024", "2024-01"));
}

#[test]
fn dates_agree_with_a_model_at_every_precision() {
    let mut random = Seeded::new(42);
    for _ in 0..300 {
        let (held, wanted) = (day(&mut random), day(&mut random));
        for places in 1..=3 {
            let cut: Vec<u64> = held.iter().copied().take(places).collect();
            let order = cut.cmp(&wanted.iter().copied().take(places).collect::<Vec<_>>());
            for op in OPS {
                let (shown, asked) = (written(&held, 3), written(&wanted, places));
                assert_eq!(passes(op, &shown, &asked), model(op, order), "{shown} {op:?} {asked}");
            }
        }
    }
}

#[test]
fn text_compares_by_order_of_its_characters() {
    assert!(passes(Op::Is, "note", "note"));
    assert!(!passes(Op::Is, "notes", "note"));
    assert!(passes(Op::Above, "pear", "apple"));
    assert!(passes(Op::Below, "apple", "pear"));
    assert!(passes(Op::AtLeast, "pear", "pear"));
    assert!(passes(Op::AtMost, "pear", "pear"));
}

#[test]
fn text_against_a_number_compares_as_text() {
    assert!(passes(Op::Above, "abc", "5"));
    assert!(passes(Op::Is, "x1", "x1"));
    assert!(!passes(Op::Is, "five", "5"));
}

#[test]
fn a_star_with_equals_matches_any_run() {
    assert!(passes(Op::Is, "release-notes", "release*"));
    assert!(passes(Op::Is, "release-notes", "*notes"));
    assert!(passes(Op::Is, "release-notes", "rel*-n*s"));
    assert!(passes(Op::Is, "anything", "*"));
    assert!(passes(Op::Is, "", "*"));
    assert!(!passes(Op::Is, "release-notes", "note*"));
    assert!(!passes(Op::Is, "release-notes", "*note"));
    assert!(!passes(Op::Is, "ab", "ab*b"));
    assert!(passes(Op::Is, "abb", "ab*b"));
}

#[test]
fn a_glob_matches_like_a_simple_model_over_a_small_alphabet() {
    let mut random = Seeded::new(43);
    let letters = ["a", "b"];
    let draw = |random: &mut Seeded, stars: bool| -> String {
        let count = random.below(6);
        (0..count)
            .map(|_| {
                let at = usize::try_from(random.below(if stars { 3 } else { 2 })).unwrap_or(0);
                letters.get(at).copied().unwrap_or("*")
            })
            .collect()
    };
    for _ in 0..500 {
        let (text, pattern) = (draw(&mut random, false), draw(&mut random, true));
        assert_eq!(passes(Op::Is, &text, &pattern), glob(&text, &pattern), "{text:?} vs {pattern:?}");
    }
}

fn glob(word: &str, pattern: &str) -> bool {
    match pattern.split_once('*') {
        None => word == pattern,
        Some((head, tail)) => {
            let Some(rest) = word.strip_prefix(head) else { return false };
            (0..=rest.len()).filter_map(|from| rest.get(from..)).any(|later| glob(later, tail))
        }
    }
}

#[test]
fn a_star_matters_only_for_equals() {
    assert!(passes(Op::Above, "b", "a*"));
    assert!(!passes(Op::Below, "b", "a*"));
    assert!(!passes(Op::Is, "b", "a*"));
}
