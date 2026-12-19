use serde_json::{Value, json};
use sift_engine::reply::Reply;

use crate::rig::{Hosted, Tested, at};

const DOC: &str =
    "# Top\n\nintro text\n\n## Alpha\n\nalpha body\n\n### Deep\n\ndeep body\n\n## Beta\n\nbeta Caf\u{e9} body\n";

fn hosted() -> Result<Hosted, Box<dyn std::error::Error>> {
    let flat = "one\ntwo needle\nthree\nNEEDLE four\nfive";
    let first = "---\nyear: 2020\ntype: note\n---\nthe gull cries";
    let second = "---\nyear: 2024\ntype: memo\n---\na gull in flight";
    Hosted::filed(&[("n.md", DOC), ("flat.txt", flat), ("a.md", first), ("b.md", second), ("c.md", "a gull alone")])
}

fn texts(value: &Value) -> Vec<String> {
    at(value, "/documents/0/text").lines().map(str::to_owned).collect()
}

fn paths(value: &Value) -> Vec<String> {
    let listed = value.get("hits").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut found: Vec<String> = listed
        .iter()
        .filter_map(|hit| hit.get("at").and_then(Value::as_str))
        .map(|at| at.rsplit_once(':').map_or(at, |(path, _)| path).to_owned())
        .collect();
    found.sort_unstable();
    found
}

#[test]
fn a_read_with_outline_answers_the_headings() -> Tested {
    let hosted = hosted()?;
    let (status, value) = hosted.value("/v1/read", r#"{"pointers": ["docs/n.md"], "outline": true}"#)?;
    assert_eq!(status, 200);
    assert_eq!(texts(&value), ["1-15 # Top", "5-12 ## Alpha", "9-12 ### Deep", "13-15 ## Beta"]);
    let (_, part) = hosted.value("/v1/read", r#"{"pointers": ["docs/n.md:9-9"], "outline": true}"#)?;
    assert_eq!(texts(&part), ["9-12 ### Deep"]);
    Ok(())
}

#[test]
fn a_read_with_find_answers_the_numbered_lines() -> Tested {
    let hosted = hosted()?;
    let (_, value) = hosted.value("/v1/read", r#"{"pointers": ["docs/flat.txt"], "find": "NeEdLe"}"#)?;
    assert_eq!(texts(&value), ["2: two needle", "4: NEEDLE four"]);
    let (_, accents) = hosted.value("/v1/read", r#"{"pointers": ["docs/n.md"], "find": "cafe"}"#)?;
    assert_eq!(texts(&accents), ["15: beta Caf\u{e9} body"]);
    Ok(())
}

#[test]
fn outline_false_and_no_find_read_the_lines() -> Tested {
    let hosted = hosted()?;
    let (_, value) = hosted.value("/v1/read", r#"{"pointers": ["docs/flat.txt:1-2"], "outline": false}"#)?;
    assert_eq!(texts(&value), ["one", "two needle"]);
    Ok(())
}

#[test]
fn an_empty_find_is_reported_for_its_pointer() -> Tested {
    let hosted = hosted()?;
    let (_, value) = hosted.value("/v1/read", r#"{"pointers": ["docs/n.md"], "find": ""}"#)?;
    assert_eq!(value.pointer("/documents"), Some(&json!([])));
    assert_eq!(value.pointer("/failed/0/pointer"), Some(&json!("docs/n.md")));
    assert_eq!(value.pointer("/failed/0/reason"), Some(&json!("`find` holds no text: give the text to find")));
    Ok(())
}

#[test]
fn where_in_a_search_returns_only_documents_whose_fields_pass() -> Tested {
    let hosted = hosted()?;
    let (_, recent) = hosted.value("/v1/search", r#"{"query": "gull", "where": "year >= 2022"}"#)?;
    assert_eq!(paths(&recent), ["docs/b.md"]);
    let (_, blank) = hosted.value("/v1/search", r#"{"query": "gull", "where": "  "}"#)?;
    assert_eq!(paths(&blank), ["docs/a.md", "docs/b.md", "docs/c.md"]);
    let (_, memos) = hosted.value("/v1/search", r#"{"query": "gull", "where": "type != note and year"}"#)?;
    assert_eq!(paths(&memos), ["docs/b.md"]);
    Ok(())
}

#[test]
fn fields_asked_for_come_back_with_each_hit_and_each_read() -> Tested {
    let hosted = hosted()?;
    let (_, found) = hosted.value("/v1/search", r#"{"query": "flight", "fields": ["year", "type"]}"#)?;
    assert_eq!(found.pointer("/hits/0/fields"), Some(&json!({ "type": "memo", "year": "2024" })));
    let (_, read) = hosted.value("/v1/read", r#"{"pointers": "docs/b.md", "fields": "year"}"#)?;
    assert_eq!(read.pointer("/documents/0/fields"), Some(&json!({ "year": "2024" })));
    Ok(())
}

#[test]
fn a_where_on_a_field_nobody_holds_is_refused_naming_it() -> Tested {
    let hosted = hosted()?;
    let (author_status, author) = hosted.value("/v1/search", r#"{"query": "gull", "where": "author = ann"}"#)?;
    assert_eq!(author_status, 400);
    let said = at(&author, "/error");
    assert!(said.contains("`author`") && said.contains("they hold: type, year"), "{said}");
    let (bare_status, bare) = hosted.value("/v1/search", r#"{"query": "gull", "where": "year >"}"#)?;
    assert_eq!(bare_status, 400);
    assert!(at(&bare, "/error").contains("`year >` lacks a value"));
    Ok(())
}

#[test]
fn collections_list_their_fields() -> Tested {
    let hosted = hosted()?;
    let (_, value) = hosted.value("/v1/collections", "")?;
    let expected = json!([
        { "name": "type", "kind": "text", "common": ["memo", "note"], "values": 2 },
        { "name": "year", "kind": "number", "common": ["2020", "2024"], "values": 2 },
    ]);
    assert_eq!(value.pointer("/collections/0/fields"), Some(&expected));
    Ok(())
}

#[test]
fn a_sync_reports_all_failures_and_lists_the_first_hundred() -> Tested {
    let bad: Vec<(String, &str)> = (0..130).map(|number| (format!("bad/b{number:03}.jsonl"), "{\n")).collect();
    let files: Vec<(&str, &str)> = bad.iter().map(|(path, text)| (path.as_str(), *text)).collect();
    let hosted = Hosted::filed(&files)?;
    let Reply::Synced(synced) = &hosted.synced else { return Err("no sync reply".into()) };
    let one = synced.first().ok_or("a sync of the collection")?;
    assert_eq!((one.failures, one.failed.len()), (130, 100));
    assert_eq!(one.failed.first().map(|skipped| skipped.path.as_str()), Some("bad/b000.jsonl"));
    assert_eq!(one.failed.last().map(|skipped| skipped.path.as_str()), Some("bad/b099.jsonl"));
    Ok(())
}
