use std::time::Duration;

use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::markup::{markdown, plain};
use sift_core::passages::Policy;
use sift_core::time::Deadline;
use sift_index::segment::built;
use sift_search::answer::{Learned, Request};
use sift_search::fields::{Field, fields, holds};
use sift_search::search;
use sift_store::manifest::{Manifest, Segment};
use sift_sync::convert::drafted;
use sift_testkit::kit::Kit;

use crate::reading::io;

type Tested = Result<(), Box<dyn std::error::Error>>;

const fn note() -> &'static str {
    "---\nyear: 2020\ntype: note\nday: 2024-05-17\n---\nthe gull cries\n"
}

fn asked(kit: &Kit, filter: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let request = Request {
        queries: vec!["gull".to_owned()],
        size: 100_000,
        filter: Some(filter.to_owned()),
        ..Request::one("", 0)
    };
    let answer = search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())?;
    let mut names: Vec<String> = answer.hits.iter().map(|hit| hit.at.clone()).collect();
    names.sort_unstable();
    Ok(names)
}

#[test]
fn a_column_segment_answers_field_filters_and_field_listing() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", note());
    kit.tree.put("b.md", "---\nyear: 2021\ntype: memo\nday: 2024-06-01\n---\na gull flies\n");
    kit.sync()?;
    let described = fields(&kit.collection.snapshot(), io(&kit), usize::MAX)?.fields;
    let names: Vec<(&str, &str)> = described.iter().map(|field| (field.name.as_str(), field.kind.as_str())).collect();
    assert_eq!(names, [("day", "date"), ("type", "text"), ("year", "number")]);
    assert_eq!(asked(&kit, "year >= 2021")?, ["kit/b.md:1-6"]);
    assert_eq!(asked(&kit, "type = memo")?, ["kit/b.md:1-6"]);
    assert_eq!(asked(&kit, "day < 2024-06")?, ["kit/a.md:1-6"]);
    assert_eq!(asked(&kit, "year")?, ["kit/a.md:1-6", "kit/b.md:1-6"]);
    Ok(())
}

#[test]
fn fields_of_mixed_kinds_across_segments_become_text() -> Tested {
    let kit = Kit::new()?;
    for (number, year) in ["2020", "2021", "2022", "note"].iter().enumerate() {
        kit.tree.put(&format!("d{number}.md"), &format!("---\nyear: {year}\n---\nthe gull {number}\n"));
    }
    kit.sync()?;
    let held = fields(&kit.collection.snapshot(), io(&kit), usize::MAX)?.fields;
    let year = held.iter().find(|field| field.name == "year").ok_or("year")?;
    assert_eq!((year.kind.as_str(), year.values), ("text", 4));
    assert_eq!(year.common, ["2020", "2021", "2022", "note"]);
    assert!(holds(&kit.collection.snapshot(), io(&kit), "year")?);
    Ok(())
}

fn segment_of(kit: &Kit, name: &str, values: &[String]) -> Result<Segment, Box<dyn std::error::Error>> {
    let drafts = values
        .iter()
        .enumerate()
        .map(|(number, value)| {
            let text = format!("{name} passage {number}");
            let held = [FieldValue { name: "f".to_owned(), value: value.clone() }];
            drafted(ContentHash::of(text.as_bytes()), plain(&text), &held, Policy::STANDARD)
        })
        .collect();
    Ok(built(&kit.collection, kit.collection.fresh(), drafts)?)
}

fn published(kit: &Kit, segments: Vec<Segment>) -> Result<Vec<Field>, Box<dyn std::error::Error>> {
    kit.collection.turn().publish(Manifest { segments, ..Manifest::default() })?;
    Ok(fields(&kit.collection.snapshot(), io(kit), usize::MAX)?.fields)
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

#[test]
fn the_listed_counts_of_segments_are_summed_into_the_common_values() -> Tested {
    let kit = Kit::new()?;
    let first = segment_of(&kit, "first", &words("a a a b"))?;
    let second = segment_of(&kit, "second", &words("a b b c"))?;
    let listed = published(&kit, vec![first, second])?;
    let field = listed.first().ok_or("a field")?;
    assert_eq!((field.name.as_str(), field.common.clone(), field.values), ("f", words("a b c"), 3));
    Ok(())
}

#[test]
fn the_common_values_are_the_five_with_the_largest_sums_and_ties_go_by_value() -> Tested {
    let kit = Kit::new()?;
    let first = segment_of(&kit, "first", &words("g g f f e d c b a"))?;
    let second = segment_of(&kit, "second", &words("h h h"))?;
    let listed = published(&kit, vec![first, second])?;
    let field = listed.first().ok_or("a field")?;
    assert_eq!(field.common, words("h f g a b"));
    assert_eq!(field.values, 8);
    Ok(())
}

#[test]
fn the_number_of_values_is_the_largest_one_of_a_segment_unless_all_are_listed() -> Tested {
    let kit = Kit::new()?;
    let many: Vec<String> = (0..70).map(|number| format!("v{number:02}")).collect();
    let wide = segment_of(&kit, "wide", &many)?;
    let narrow = segment_of(&kit, "narrow", &words("w0 w1 w2 w3 w4"))?;
    let listed = published(&kit, vec![wide, narrow])?;
    let field = listed.first().ok_or("a field")?;
    assert_eq!(field.values, 70);
    assert_eq!(field.common, words("v00 v01 v02 v03 v04"));
    Ok(())
}

#[test]
fn kinds_that_differ_between_segments_give_text() -> Tested {
    let kit = Kit::new()?;
    let numbers = segment_of(&kit, "numbers", &words("1 2 3"))?;
    let named = segment_of(&kit, "named", &words("note"))?;
    let listed = published(&kit, vec![numbers, named])?;
    let field = listed.first().ok_or("a field")?;
    assert_eq!((field.kind.as_str(), field.values), ("text", 4));
    Ok(())
}

#[test]
fn a_column_that_holds_only_empty_rows_does_not_hold_its_field() -> Tested {
    let kit = Kit::new()?;
    let ghost = vec![FieldValue { name: "ghost".to_owned(), value: "1".to_owned() }];
    let drafts = vec![
        drafted(ContentHash::of(b"empty"), markdown(""), &ghost, Policy::STANDARD),
        drafted(ContentHash::of(b"body"), plain("a gull passage"), &[], Policy::STANDARD),
    ];
    let segment = built(&kit.collection, kit.collection.fresh(), drafts)?;
    kit.collection.turn().publish(Manifest { segments: vec![segment], ..Manifest::default() })?;
    let snapshot = kit.collection.snapshot();
    assert!(!holds(&snapshot, io(&kit), "ghost")?);
    assert_eq!(fields(&snapshot, io(&kit), usize::MAX)?.fields, Vec::new());
    Ok(())
}
