use sift_index::columns::ColumnKind;
use sift_index::frequent::{LISTED, Tallied};
use sift_index::segment::Derived;

use crate::columns::{built_rows, draft, field, tallied};
use crate::rig::{Rig, Tested};

struct Summed {
    kind: ColumnKind,
    distinct: u64,
    listed: Vec<Tallied>,
}

fn summed(values: &[String]) -> Result<Summed, Box<dyn std::error::Error>> {
    let rig = Rig::new();
    let drafts: Vec<Derived> =
        values.iter().enumerate().map(|(number, value)| draft(number, &[field("f", value)])).collect();
    let (rows, _) = built_rows(&rig, drafts)?;
    let summary = rows.columns().summary("f").ok_or("a summary")?;
    Ok(Summed { kind: summary.kind, distinct: summary.distinct, listed: summary.listed.to_vec() })
}

fn texts(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

fn singles(from: usize, to: usize) -> Vec<String> {
    (from..=to).map(|number| format!("v{number:05}")).collect()
}

#[test]
fn a_summary_lists_the_most_frequent_values_with_exact_counts_and_their_number() -> Tested {
    let found = summed(&texts(&["red", "red", "blue", "red", "green", "blue"]))?;
    assert_eq!(found.kind, ColumnKind::Text);
    assert_eq!(found.distinct, 3);
    assert_eq!(found.listed, [tallied("red", 3), tallied("blue", 2), tallied("green", 1)]);
    Ok(())
}

#[test]
fn a_summary_lists_at_most_64_values_of_the_ones_it_counted() -> Tested {
    let found = summed(&singles(0, 69))?;
    assert_eq!(found.distinct, 70);
    assert_eq!(found.listed.len(), LISTED);
    assert_eq!(found.listed.first(), Some(&tallied("v00000", 1)));
    assert_eq!(found.listed.last(), Some(&tallied("v00063", 1)));
    Ok(())
}

#[test]
fn a_summary_of_more_than_10000_values_keeps_the_frequent_one_and_counts_up_to_10000() -> Tested {
    let mut values = vec!["rep".to_owned(); 500];
    values.extend(singles(1, 10_100));
    let found = summed(&values)?;
    assert_eq!(found.distinct, 10_000);
    assert_eq!(found.listed.len(), LISTED);
    assert_eq!(found.listed.first(), Some(&tallied("rep", 499)));
    let rest: Vec<Tallied> = singles(10_001, 10_063).iter().map(|value| tallied(value, 1)).collect();
    assert_eq!(found.listed.get(1..), Some(rest.as_slice()));
    Ok(())
}

#[test]
fn a_value_over_256_bytes_is_counted_and_never_listed() -> Tested {
    let long = "x".repeat(257);
    let found = summed(&[long.clone(), "short".to_owned(), long, "y".repeat(300)])?;
    assert_eq!(found.distinct, 3);
    assert_eq!(found.listed, [tallied("short", 1)]);
    Ok(())
}

#[test]
fn a_value_of_256_bytes_is_listed() -> Tested {
    let fit = "x".repeat(256);
    let found = summed(&[fit.clone(), "short".to_owned()])?;
    assert_eq!(found.distinct, 2);
    assert_eq!(found.listed, [tallied("short", 1), tallied(&fit, 1)]);
    Ok(())
}

#[test]
fn a_word_after_more_numbers_than_are_counted_makes_the_column_text() -> Tested {
    let mut values: Vec<String> = (0..10_050).map(|number| number.to_string()).collect();
    values.push("word".to_owned());
    let found = summed(&values)?;
    assert_eq!(found.kind, ColumnKind::Text);
    assert_eq!(found.distinct, 10_000);
    Ok(())
}

#[test]
fn the_kind_of_a_column_follows_all_of_its_values() -> Tested {
    assert_eq!(summed(&texts(&["1", "2.5", "-3"]))?.kind, ColumnKind::Number);
    assert_eq!(summed(&texts(&["2024-05-17", "2025-01-02"]))?.kind, ColumnKind::Date);
    assert_eq!(summed(&texts(&["2024-05-17", "10"]))?.kind, ColumnKind::Text);
    Ok(())
}

#[test]
fn kinds_joined_across_segments_stay_when_equal_and_are_text_otherwise() {
    let kinds = [ColumnKind::Number, ColumnKind::Date, ColumnKind::Text];
    for one in kinds {
        for other in kinds {
            let wanted = if one == other { one } else { ColumnKind::Text };
            assert_eq!(one.joined(other), wanted, "{one:?} with {other:?}");
        }
    }
}
