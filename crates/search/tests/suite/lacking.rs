use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_search::answer::{Answer, LACKING, Learned, Refusal, Request};
use sift_search::{search, search_beside};
use sift_store::manifest::text_name;
use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn filtered(kit: &Kit, filter: &str) -> Result<Answer, Refusal> {
    let request = Request { filter: Some(filter.to_owned()), ..Request::one("gull", 4_000) };
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())
}

#[test]
fn a_filter_on_a_field_that_lies_in_a_damaged_segment_is_answered_with_what_is_lacking() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "---\nyear: 2020\n---\na gull");
    kit.sync()?;
    let first = kit.collection.snapshot().manifest().segments.first().map(|segment| segment.id).ok_or("a segment")?;
    kit.tree.put("b.md", "another gull");
    kit.sync()?;
    let files = Arc::new(kit.files.faults.restarted());
    files.faults.damage(&PathBuf::from("store").join(text_name(first)), 0);
    let hurt = kit.again(&files)?;
    let answer = filtered(&hurt, "year = 2020")?;
    let told = format!("kit is not known to hold a field `year`; kit {LACKING}");
    assert_eq!((answer.hits.len(), answer.partial.as_deref()), (0, Some(told.as_str())));
    Ok(())
}

#[test]
fn a_filter_on_a_collection_that_was_never_synced_is_not_refused() -> Tested {
    let kit = Kit::new()?;
    let answer = filtered(&kit, "year = 2020")?;
    assert_eq!(
        (answer.hits.len(), answer.partial.as_deref()),
        (0, Some("kit holds no field `year`; kit holds nothing yet: sync fills it"))
    );
    kit.tree.put("b.md", "another gull");
    kit.sync()?;
    let told = "no searched collection holds the field `year` the filter names; they hold: none";
    assert_eq!(filtered(&kit, "year = 2020").err(), Some(Refusal::Request(told.to_owned())));
    Ok(())
}

#[test]
fn the_fields_asked_for_are_bounded_in_number_and_in_length() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("b.md", "another gull");
    kit.sync()?;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let asked = |fields: Vec<String>| {
        let request = Request { fields, ..Request::one("gull", 4_000) };
        search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())
    };
    let named = |count: usize, length: usize| (0..count).map(|_| "x".repeat(length)).collect::<Vec<_>>();
    assert_eq!(asked(named(64, 1))?.hits.len(), 1);
    assert_eq!(asked(named(1, 2_000))?.hits.len(), 1);
    let many = Refusal::Request("give at most 64 fields to show, not 65".to_owned());
    assert_eq!(asked(named(65, 1)).err(), Some(many));
    let long = Refusal::Request("the names of the fields to show hold more than 2000 bytes".to_owned());
    assert_eq!(asked(named(1, 2_001)).err(), Some(long));
    Ok(())
}

#[test]
fn a_search_beside_another_engine_notes_a_field_that_its_own_collections_lack() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("b.md", "another gull");
    kit.sync()?;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let request = Request { filter: Some("year = 2020".to_owned()), ..Request::one("gull", 4_000) };
    let answer = search_beside(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())?;
    assert_eq!((answer.hits.len(), answer.partial.as_deref()), (0, Some("kit holds no field `year`")));
    Ok(())
}

#[test]
fn a_field_to_show_that_a_damaged_segment_may_hold_is_not_said_to_be_held_nowhere() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "a gull");
    kit.sync()?;
    let first = kit.collection.snapshot().manifest().segments.first().map(|segment| segment.id).ok_or("a segment")?;
    kit.tree.put("b.md", "another gull");
    kit.sync()?;
    let files = Arc::new(kit.files.faults.restarted());
    files.faults.damage(&PathBuf::from("store").join(text_name(first)), 0);
    let hurt = kit.again(&files)?;
    let deadline = Deadline::within(hurt.clock.as_ref(), Duration::from_secs(30));
    let request = Request { fields: vec!["year".to_owned()], ..Request::one("gull", 4_000) };
    let answer = search(&hurt.pool, &hurt.scopes(), &request, deadline, &Learned::default())?;
    let told = "no collection searched here is known to hold the field `year` the fields name; they hold: none";
    assert_eq!(answer.partial, Some(format!("{told}; kit {LACKING}")));
    Ok(())
}

#[test]
fn a_field_that_no_collection_here_holds_is_said_so_beside_another_engine() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("a.md", "a gull");
    kit.sync()?;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let request = Request { fields: vec!["year".to_owned()], ..Request::one("gull", 4_000) };
    let answer = search_beside(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())?;
    let told = "no collection searched here holds the field `year` the fields name; they hold: none";
    assert_eq!((answer.hits.len(), answer.partial.as_deref()), (1, Some(told)));
    Ok(())
}
