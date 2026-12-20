use std::time::Duration;

use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::markup::{markdown, plain};
use sift_core::passages::Policy;
use sift_core::time::Deadline;
use sift_index::segment::built;
use sift_search::answer::{Learned, Request};
use sift_search::fields::{fields, holds};
use sift_search::search;
use sift_store::manifest::Manifest;
use sift_sync::convert::drafted;
use sift_testkit::kit::Kit;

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
        compact: false,
        fields: Vec::new(),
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
    let described = fields(
        kit.collection.io(Deadline::within(kit.clock.as_ref(), Duration::from_secs(30))),
        &kit.collection.snapshot(),
    )?;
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
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let held = fields(kit.collection.io(deadline), &kit.collection.snapshot())?;
    let year = held.iter().find(|field| field.name == "year").ok_or("year")?;
    assert_eq!((year.kind.as_str(), year.values), ("text", 4));
    assert_eq!(year.common, ["2020", "2021", "2022", "note"]);
    assert!(holds(kit.collection.io(deadline), &kit.collection.snapshot(), "year")?);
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
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let snapshot = kit.collection.snapshot();
    assert!(!holds(kit.collection.io(deadline), &snapshot, "ghost")?);
    let listed = fields(kit.collection.io(deadline), &snapshot)?;
    assert_eq!(listed, Vec::new());
    Ok(())
}
