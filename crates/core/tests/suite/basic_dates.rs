use std::cmp::Ordering;

use sift_core::fields::date_like;
use sift_core::filter::{Op, Operand, ValueKind, passes, value_kind, value_order, value_sorting};
use sift_testkit::seeded::Seeded;

#[test]
fn a_day_and_time_written_without_marks_is_the_instant_written_with_them() {
    let extended = "2024-05-17t10:15:00";
    for basic in ["20240517t101500", "20240517t101500z", "20240517t101500-0500", "20240517t101500.25", "20240517t10:15"]
    {
        assert_eq!((value_kind(basic), date_like(basic)), (ValueKind::Date, true), "{basic}");
        assert_eq!(value_order(basic, "2024-05-17"), Some(Ordering::Equal), "{basic}");
        assert_eq!(value_order(extended, basic), Some(Ordering::Equal), "{basic}");
    }
    assert_eq!(value_order("20240517t101500", extended), Some(Ordering::Equal));
    assert_eq!(value_sorting("20240517t101500", extended), Ordering::Equal);
    assert_eq!(value_order("20240517t1015", "2024-05-17t10:15"), Some(Ordering::Equal));
}

#[test]
fn a_moment_without_marks_lies_between_those_before_and_after_it() {
    let held = "20240517t101500";
    for (wanted, order) in [
        ("2024-05-16", Ordering::Greater),
        ("2024-05-18", Ordering::Less),
        ("2024-06", Ordering::Less),
        ("2023", Ordering::Greater),
        ("20240517t101459", Ordering::Greater),
        ("20240517t1016", Ordering::Less),
        ("20241231t000000", Ordering::Less),
    ] {
        assert_eq!(value_order(held, wanted), Some(order), "{wanted}");
    }
    assert_eq!(value_sorting(held, "2024-05-17"), Ordering::Greater);
}

#[test]
fn a_run_of_digits_without_a_time_stays_a_number_beside_numbers() {
    assert_eq!(value_kind("20240517"), ValueKind::Decimal);
    assert_eq!(value_order("20240517", "20240516"), Some(Ordering::Greater));
    let numbers = ["999", "9999999", "20240517", "100000000"];
    for pair in numbers.windows(2) {
        let [one, next] = pair else { continue };
        assert_eq!((value_order(one, next), value_sorting(one, next)), (Some(Ordering::Less), Ordering::Less));
    }
}

const EQUAL: [bool; 3] = [true, false, false];
const BELOW: [bool; 3] = [false, true, false];
const ABOVE: [bool; 3] = [false, false, true];

fn passing(held: &str, wanted: &str) -> [bool; 3] {
    [Op::Is, Op::Below, Op::Above].map(|op| passes(op, held, &Operand::Written(wanted.to_owned())))
}

#[test]
fn eight_digits_beside_a_date_are_the_day_they_name() {
    for (held, wanted, found) in [
        ("20240517t101500", "20240517", EQUAL),
        ("20240517t101500", "20240516", ABOVE),
        ("20240517t101500", "20240518", BELOW),
        ("2024-05-17t10:15", "20240517", EQUAL),
        ("20240517", "20240517t101500", BELOW),
        ("20240517", "20240517t000000", EQUAL),
        ("20240517", "20240517t1200", BELOW),
        ("20240517", "20250101t0000", BELOW),
        ("20240517", "20231231t2359", ABOVE),
        ("20240517", "2024-05-17", EQUAL),
        ("2024-05-17", "20240517", EQUAL),
        ("20240517", "2024-05", EQUAL),
        ("20240517", "2024-06", BELOW),
        ("2024-05-16", "20240517", BELOW),
        ("2024-05-18", "20240517", ABOVE),
        ("2024-05", "20240517", BELOW),
    ] {
        assert_eq!(passing(held, wanted), found, "{held} against {wanted}");
    }
}

#[test]
fn a_date_with_marks_or_colons_is_parted_by_them_whatever_its_length() {
    for (one, other) in [
        ("2024-5-1t10", "2024-05-01t10"),
        ("2024-05-17t1:15", "2024-05-17t01:15"),
        ("2024-05-17t1:15", "2024-05-17t0115"),
        ("2024-05-17t1:15:0", "2024-05-17t01:15:00"),
        ("2024-05-17t10:1:5", "2024-05-17t10:01:05"),
    ] {
        assert_eq!(value_order(one, other), Some(Ordering::Equal), "{one}");
        assert_eq!(value_order(other, one), Some(Ordering::Equal), "{one}");
    }
}

fn date(random: &mut Seeded) -> String {
    let year = if random.below(2) == 0 { 2024 } else { 2025 };
    let (month, day) = (random.below(3), random.below(3));
    let (hour, minute) = (random.below(2), random.below(2));
    match random.below(6) {
        0 => format!("{year}-{month:02}"),
        1 => format!("{year}-{month}-{day}"),
        2 => format!("{year}{month:02}{day:02}t{hour:02}{minute:02}"),
        3 => format!("{year}{month:02}{day:02}t{hour:02}{minute:02}{day:02}"),
        4 => format!("{year}{month:02}{day:02}"),
        _ => format!("{year}-{month:02}-{day:02}t{hour:02}:{minute:02}"),
    }
}

#[test]
fn what_lies_between_the_smallest_and_largest_date_of_a_column_compares_between_them() {
    let mut random = Seeded::new(0x51f7_0905);
    for _ in 0..20_000 {
        let mut held: Vec<String> = std::iter::repeat_with(|| date(&mut random)).take(4).collect();
        held.retain(|value| value_kind(value) == ValueKind::Date);
        held.sort_by(|one, next| value_sorting(one, next));
        let wanted = date(&mut random);
        let orders: Vec<Option<Ordering>> = held.iter().map(|value| value_order(value, &wanted)).collect();
        assert!(orders.iter().all(Option::is_some) && orders.is_sorted(), "{held:?} against {wanted}: {orders:?}");
    }
}
