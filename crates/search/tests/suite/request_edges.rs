use std::fmt::Write;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_search::answer::{Answer, Learned, MOST_FILTER, Refusal, Request, check};
use sift_search::fields::fields;
use sift_search::search;
use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn asked(kit: &Kit, queries: &[&str]) -> Result<Answer, Refusal> {
    let queries = queries.iter().map(|query| (*query).to_owned()).collect();
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    search(
        &kit.pool,
        &kit.scopes(),
        &Request { queries, size: 100_000, filter: None, compact: false, fields: Vec::new() },
        deadline,
        &Learned::default(),
    )
}

#[test]
fn a_filter_may_hold_two_thousand_characters_and_not_one_more() {
    let request = |length: usize| Request {
        queries: vec!["a".to_owned()],
        size: 10,
        filter: Some("y".repeat(length)),
        compact: false,
        fields: Vec::new(),
    };
    assert_eq!(check(&request(MOST_FILTER)), Ok(()));
    let refusal = check(&request(MOST_FILTER + 1)).err().map(|refusal| refusal.to_string());
    assert_eq!(refusal.as_deref(), Some("the filter holds more than 2000 characters"));
}

#[test]
fn a_word_no_phrasing_finds_is_listed_once_however_many_phrasings_hold_it() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("n.md", "alpha beta gamma");
    kit.sync()?;
    let answer = asked(&kit, &["qqzz alpha", "qqzz beta", "qqzz gamma"])?;
    let names: Vec<&str> = answer.absent.iter().map(|missing| missing.word.as_str()).collect();
    assert_eq!(names, ["qqzz"]);
    Ok(())
}

#[test]
fn a_field_lists_at_most_ten_thousand_distinct_values() -> Tested {
    let kit = Kit::new()?;
    let mut records = String::new();
    for number in 0..10_001 {
        writeln!(records, "{{\"id\": \"r{number}\", \"text\": \"body\", \"code\": \"c{number}\"}}")?;
    }
    kit.tree.put("data/codes.jsonl", &records);
    kit.sync()?;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let held = fields(kit.collection.io(deadline), &kit.collection.snapshot())?;
    let code = held.iter().find(|field| field.name == "code").ok_or("the code field")?;
    assert_eq!(code.values, 10_000);
    Ok(())
}
