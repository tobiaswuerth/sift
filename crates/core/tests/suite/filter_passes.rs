use std::cmp::Ordering;

use sift_core::filter::{Op, Operand, ValueKind, numeric, value_kind, value_order, value_sorting};
use sift_testkit::seeded::Seeded;

const OPS: [Op; 5] = [Op::Is, Op::Below, Op::AtMost, Op::Above, Op::AtLeast];

fn passes(op: Op, held: &str, wanted: &str) -> bool {
    sift_core::filter::passes(op, held, &Operand::Written(wanted.to_owned()))
}

fn quoted(op: Op, held: &str, wanted: &str) -> bool {
    sift_core::filter::passes(op, held, &Operand::Quoted(wanted.to_owned()))
}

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
    i64::try_from(random.below(2001)).unwrap_or(0).saturating_sub(1000)
}

fn day(random: &mut Seeded) -> Vec<u64> {
    vec![
        1990_u64.saturating_add(random.below(40)),
        1_u64.saturating_add(random.below(12)),
        1_u64.saturating_add(random.below(28)),
    ]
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
fn a_comparison_stays_within_one_kind_so_that_no_order_runs_in_a_circle() {
    let circle = (passes(Op::Below, "9", "10"), passes(Op::Below, "10", "1a"), passes(Op::Below, "1a", "9"));
    assert_eq!(circle, (true, false, false));
    assert!(passes(Op::Is, "x1", "x1"));
    assert!(!passes(Op::Is, "five", "5"));
    for op in [Op::Below, Op::Is, Op::Above] {
        assert!(!passes(op, "abc", "5"), "text against a number, {op:?}");
        assert!(!passes(op, "1.5", "abc"), "a number against text, {op:?}");
        assert!(!passes(op, "2024-05-17", "1.5"), "a date against a fraction, {op:?}");
        assert!(!passes(op, "2024-05-17", "-3"), "a date against a negative number, {op:?}");
        assert!(!passes(op, "-3", "2024-05"), "a negative number against a date, {op:?}");
        assert!(!passes(op, "2024-05-17", "abc"), "a date against text, {op:?}");
    }
}

#[test]
fn a_quoted_value_compares_as_text_with_any_value_and_its_star_is_a_star() {
    assert!(quoted(Op::Above, "abc", "5"));
    assert!(quoted(Op::Below, "10", "9"));
    assert!(quoted(Op::AtLeast, "2024-05-17", "2024"));
    assert!(quoted(Op::Below, "2024-05-17", "2025"));
    assert!(!quoted(Op::Is, "2024-05-17", "2024"));
    assert!(!quoted(Op::Is, "007", "7"));
    assert!(!quoted(Op::Is, "release-notes", "release*"));
    assert!(quoted(Op::Is, "release*", "release*"));
}

#[test]
fn dates_compare_part_by_part_as_numbers() {
    assert!(passes(Op::Is, "2024-5-7", "2024-05"));
    assert!(passes(Op::Below, "2024-5-7", "2024-10"));
    assert!(passes(Op::Above, "2024-10-01", "2024-9"));
    assert!(passes(Op::Below, "2024", "2024-01"));
    assert!(passes(Op::Above, "12345-1", "999"));
    assert!(!passes(Op::Is, "2024-05", "2024-05-01"));
}

#[test]
fn only_text_that_is_no_number_no_date_and_no_pattern_can_be_met_by_its_term_alone() {
    let exact = |wanted: &Operand| wanted.exact().map(str::to_owned);
    assert_eq!(exact(&Operand::Written("note".to_owned())), Some("note".to_owned()));
    assert_eq!(exact(&Operand::Quoted("2024*".to_owned())), Some("2024*".to_owned()));
    for other in ["2024", "1.5", "1e3", "2024-05", "note*"] {
        assert_eq!(exact(&Operand::Written(other.to_owned())), None, "{other}");
    }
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
    let draw = |source: &mut Seeded, stars: bool| -> String {
        let count = source.below(6);
        (0..count)
            .map(|_| {
                let at = usize::try_from(source.below(if stars { 3 } else { 2 })).unwrap_or(0);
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

#[test]
fn whole_numbers_past_the_precision_of_a_float_compare_exactly() {
    let (held, wanted) = ("9007199254740993", "9007199254740992");
    let found = [Op::Is, Op::Above, Op::AtMost].map(|op| passes(op, held, wanted));
    let padded = [Op::Is, Op::Above].map(|op| passes(op, "007", "7"));
    assert_eq!([found.as_slice(), padded.as_slice()].concat(), [false, true, false, true, false]);
}

#[test]
fn decimals_of_any_length_compare_exactly() {
    let below = |held: &str, wanted: &str| [Op::Below, Op::Is, Op::Above].map(|op| passes(op, held, wanted));
    assert_eq!(
        below("170141183460469231731687303715884105726", "170141183460469231731687303715884105728"),
        [true, false, false]
    );
    assert_eq!(
        below("-340282366920938463463374607431768211456", "-340282366920938463463374607431768211455"),
        [true, false, false]
    );
    assert_eq!(below("9007199254740992", "9007199254740992.5"), [true, false, false]);
    assert_eq!(below("9007199254740993", "9007199254740992.5"), [false, false, true]);
    assert_eq!(below("0.25", ".5"), [true, false, false]);
    assert_eq!(below("-0", "0.000"), [false, true, false]);
    assert_eq!(below("+7.50", "007.5"), [false, true, false]);
    assert_eq!(below("1e3", "999"), [false, false, true]);
    assert_eq!([".", "-", "+", ""].map(|held| passes(Op::Is, held, "0")), [false; 4]);
}

#[test]
fn words_that_a_float_parser_takes_for_numbers_are_text() {
    let found = ["nan", "inf", "infinity", "NaN"].map(|held| passes(Op::Is, held, held));
    assert_eq!(found, [true; 4]);
    assert_eq!([passes(Op::Below, "inf", "nap"), passes(Op::Above, "1e3", "999.5")], [true, true]);
}

#[test]
fn values_are_classified_and_ordered_as_the_filter_compares_them() {
    let kinds = ["1", "1e3", "2024-05", "note"].map(value_kind);
    assert_eq!(kinds, [ValueKind::Decimal, ValueKind::Float, ValueKind::Date, ValueKind::Text]);
    assert_eq!(value_order("2", "10"), Some(Ordering::Less));
    assert_eq!(value_order("2", "note"), None);
    assert_eq!(value_order("note", "other"), Some(Ordering::Less));
}

#[test]
fn a_date_with_a_time_compares_with_a_date_at_the_precision_of_the_day() {
    let held = "2031-03-05t08:30:00";
    for (wanted, order) in [
        ("2031-03-01", Ordering::Greater),
        ("2031-03-05", Ordering::Equal),
        ("2031-03-06", Ordering::Less),
        ("2031-03", Ordering::Equal),
        ("2031", Ordering::Equal),
        ("2032", Ordering::Less),
    ] {
        assert_eq!(value_order(held, wanted), Some(order), "{wanted}");
    }
    assert_eq!(value_kind(held), ValueKind::Date);
}

#[test]
fn two_dates_with_times_compare_by_their_times_and_a_date_alone_stands_for_the_start_of_its_day() {
    for (held, wanted, order) in [
        ("2031-03-05t08:30:00", "2031-03-05t08:30:00", Ordering::Equal),
        ("2031-03-05t08:30:00", "2031-03-05t09:00", Ordering::Less),
        ("2031-03-05t10:00:00", "2031-03-05t9:59:59", Ordering::Greater),
        ("2031-03-05t08:30:00", "2031-03-05t08", Ordering::Equal),
        ("2031-03-05t08:30:00", "2031-03-04t23:59", Ordering::Greater),
        ("2031-03-05", "2031-03-05t00:00:00", Ordering::Equal),
        ("2031-03-05", "2031-03-05t00:00:01", Ordering::Less),
        ("2031-03-06", "2031-03-05t23:59:59", Ordering::Greater),
    ] {
        assert_eq!(value_order(held, wanted), Some(order), "{held} against {wanted}");
    }
}

#[test]
fn a_time_alone_and_a_time_without_its_day_or_with_a_broken_zone_are_text_and_meet_no_date() {
    for text in ["08:30:00", "2031-03-05t", "t08:30", "2031-03-05tz", "2031-03-05t08:30-", "2031-03-05t08:30.z"] {
        assert_eq!(value_kind(text), ValueKind::Text, "{text}");
        assert_eq!(value_order(text, "2031-03-05"), None, "{text}");
        assert_eq!(value_order("2031-03-05", text), None, "{text}");
    }
}

#[test]
fn a_time_after_a_month_or_a_year_is_met_by_that_moment_and_not_by_every_day_at_that_time() {
    let found = ["2031-03-05t08:30", "2031-03t08:30", "2031-03-00t08:30:59", "2031-03t09"]
        .map(|held| [passes(Op::Is, held, "2031-03t08:30"), passes(Op::Above, held, "2031-03t08:30")]);
    assert_eq!(found, [[false, true], [true, false], [true, false], [false, true]]);
}

#[test]
fn a_longer_date_sorts_after_the_shorter_one_it_begins_with() {
    let sorted = ["2023-12-31t23:59", "2024-0", "2024-05", "2024-5-17", "2024-05-17t08", "2024-05-17t08:30", "2024-10"];
    for pair in sorted.windows(2) {
        let [one, next] = pair else { continue };
        assert_eq!([value_sorting(one, next), value_sorting(next, one)], [Ordering::Less, Ordering::Greater]);
    }
    assert_eq!(value_sorting("2024-05", "2024-5-0t00:00"), Ordering::Equal);
}

#[test]
fn values_sort_by_their_kind_and_then_as_the_filter_compares_them() {
    let sorted = ["-10", "007", "9", "10", "1e2", "2e2", "2024-05", "9999-1", "7 notes", "alpha", "memo"];
    let mut mixed = ["memo", "1e2", "10", "2024-05", "7 notes", "007", "alpha", "9999-1", "-10", "2e2", "9"];
    mixed.sort_by(|one, next| value_sorting(one, next));
    assert_eq!(mixed, sorted);
}

fn parts(random: &mut Seeded, most: u64, mark: &str) -> String {
    let count = random.below(most).saturating_add(1);
    (0..count).map(|_| random.below(3).to_string()).collect::<Vec<_>>().join(mark)
}

fn drawn(random: &mut Seeded) -> String {
    match random.below(8) {
        0 => random.word().to_owned(),
        1 => number(random).to_string(),
        2 => format!("{}e{}", random.below(3), random.below(3)),
        3 | 4 => parts(random, 4, "-"),
        _ => format!("{}t{}", parts(random, 4, "-"), parts(random, 3, ":")),
    }
}

#[test]
fn what_lies_between_two_sorted_values_compares_between_them_with_any_operand() {
    let mut random = Seeded::new(512);
    for _ in 0..20_000 {
        let mut held = [drawn(&mut random), drawn(&mut random), drawn(&mut random)];
        held.sort_by(|one, next| value_sorting(one, next));
        let [low, middle, high] = &held;
        let wanted = drawn(&mut random);
        if [low, high, &wanted].iter().any(|value| value_kind(value) != value_kind(middle)) {
            continue;
        }
        let orders = [low, middle, high].map(|value| value_order(value, &wanted));
        assert!(orders.is_sorted(), "{held:?} against {wanted}: {orders:?}");
        assert!(orders.iter().all(Option::is_some), "{held:?} against {wanted}");
        assert_eq!(value_sorting(low, high), value_sorting(high, low).reverse());
    }
}

#[test]
fn a_number_is_what_the_filter_compares_as_one() {
    let numbers = ["1e3", "1E3", "-2.5", "+4", "007"].map(numeric);
    let words = ["nan", "", "-", "1e", "2024-05", "1_000"].map(numeric);
    assert_eq!((numbers, words), ([true; 5], [false; 6]));
}
