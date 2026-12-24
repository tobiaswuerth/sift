use std::fs;

use serde_json::{Value, json};

use crate::rig::{Tested, at, hits, json, refused, sandbox, sift, text};

fn filled() -> Result<crate::rig::Sandbox, Box<dyn std::error::Error>> {
    let kit = sandbox()?;
    let pairs = [("a.md", "2020", "note"), ("b.md", "2024", "memo")];
    for (name, year, kind) in pairs {
        fs::write(kit.notes.join(name), format!("---\nyear: {year}\ntype: {kind}\n---\nthe gull cries\n"))?;
    }
    fs::write(kit.notes.join("c.md"), "the gull has no fields\n")?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    Ok(kit)
}

fn paths(answer: &Value) -> Vec<String> {
    let mut found: Vec<String> =
        hits(answer).iter().map(|at| at.rsplit_once(':').map_or(at.as_str(), |(path, _)| path).to_owned()).collect();
    found.sort_unstable();
    found
}

#[test]
fn status_shows_the_documents_of_a_synced_folder_that_hold_pages_without_text() -> Tested {
    let kit = sandbox()?;
    let note = "---\npages: 5\npages_without_text: 2\n---\n\nthe heron waits\n";
    fs::write(kit.notes.join("scan.md"), note)?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    let status = json(&sift(&kit.home, &["status"])?)?;
    let wanted = json!({
        "documents": 1, "pages": 2, "counted_whole": true,
        "listed": [{ "path": "scan.md", "pages": 5, "without_text": 2 }]
    });
    assert_eq!(at(&status, "/collections/0/pages_without_text"), wanted);
    Ok(())
}

#[test]
fn search_with_timed_says_how_long_each_step_took_and_says_nothing_without() -> Tested {
    let kit = filled()?;
    let timed = json(&sift(&kit.home, &["search", "gull", "--timed"])?)?;
    let took = timed.get("took_ms").and_then(Value::as_object).ok_or("no times were told")?;
    let steps: Vec<&str> = took.keys().map(String::as_str).collect();
    assert_eq!(steps, ["parse", "words", "encode", "vectors", "rank", "assemble"]);
    assert_eq!(took.values().filter(|spent| spent.is_f64()).count(), 6);
    assert_eq!(paths(&timed), ["notes/a.md", "notes/b.md", "notes/c.md"]);
    let plain = json(&sift(&kit.home, &["search", "gull"])?)?;
    assert_eq!(plain.get("took_ms"), None);
    Ok(())
}

#[test]
fn search_and_read_show_the_fields_asked_for_and_a_compact_search_no_text() -> Tested {
    let kit = filled()?;
    let only = ["search", "gull", "--where", "year = 2024"];
    let shown = |more: &[&str]| -> Result<Value, Box<dyn std::error::Error>> {
        Ok(at(&json(&sift(&kit.home, &[only.as_slice(), more].concat())?)?, "/hits/0"))
    };
    let (full, compact) = (shown(&["--fields", "year,type"])?, shown(&["--compact"])?);
    assert_eq!(at(&full, "/fields"), json!({"year": "2024", "type": "memo"}));
    assert_eq!((full.get("text").is_some(), compact.get("text")), (true, None));
    let read = json(&sift(&kit.home, &["read", "notes/b.md", "--fields", "type"])?)?;
    assert_eq!(at(&read, "/documents/0/fields"), json!({"type": "memo"}));
    Ok(())
}

#[test]
fn search_with_where_returns_only_documents_whose_fields_pass() -> Tested {
    let kit = filled()?;
    let recent = json(&sift(&kit.home, &["search", "gull", "--where", "year >= 2022"])?)?;
    assert_eq!(paths(&recent), ["notes/b.md"]);
    let undated = json(&sift(&kit.home, &["search", "gull", "--where", "not year"])?)?;
    assert_eq!(paths(&undated), ["notes/c.md"]);
    let all = json(&sift(&kit.home, &["search", "gull"])?)?;
    assert_eq!(paths(&all), ["notes/a.md", "notes/b.md", "notes/c.md"]);
    Ok(())
}

#[test]
fn a_where_naming_no_held_field_exits_one_naming_the_field_and_the_held_ones() -> Tested {
    let kit = filled()?;
    let output = sift(&kit.home, &["search", "gull", "--where", "author = ann"])?;
    let (code, said) = refused(&output);
    assert_eq!(code, Some(1));
    assert!(said.contains("`author`") && said.contains("they hold: type, year"), "{said}");
    Ok(())
}

#[test]
fn a_where_that_cannot_be_read_exits_one_with_advice() -> Tested {
    let kit = filled()?;
    let output = sift(&kit.home, &["search", "gull", "--where", "year >="])?;
    let (code, said) = refused(&output);
    assert_eq!(code, Some(1));
    assert!(said.contains("the filter cannot be read: `year >=` lacks a value"), "{said}");
    Ok(())
}

#[test]
fn collections_lists_the_fields_with_kind_common_values_and_count() -> Tested {
    let kit = filled()?;
    let listed = json(&sift(&kit.home, &["collections"])?)?;
    let fields = at(&listed, "/collections/0/fields");
    let expected = json!([
        { "name": "type", "kind": "text", "common": ["memo", "note"], "values": 2 },
        { "name": "year", "kind": "number", "common": ["2020", "2024"], "values": 2 },
    ]);
    assert_eq!(fields, expected);
    Ok(())
}

#[test]
fn a_sync_counts_every_failure_and_lists_the_first_hundred_by_path() -> Tested {
    let kit = sandbox()?;
    fs::create_dir_all(kit.notes.join("bad"))?;
    for number in 0..120 {
        fs::write(kit.notes.join(format!("bad/b{number:03}.jsonl")), "{\n")?;
    }
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    let output = sift(&kit.home, &["sync", "--wait", "words"])?;
    assert_eq!(output.status.code(), Some(1), "a sync with failures exits with one");
    let synced: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(at(&synced, "/synced/0/failures"), json!(120));
    let failed = at(&synced, "/synced/0/failed");
    let listed = failed.as_array().ok_or("a list of failures")?;
    assert_eq!(listed.len(), 100);
    assert_eq!(at(&failed, "/0/path"), json!("bad/b000.jsonl"));
    assert_eq!(at(&failed, "/99/path"), json!("bad/b099.jsonl"));
    assert_eq!(at(&synced, "/synced/0/added"), json!(2));
    Ok(())
}

#[test]
fn a_sync_counts_every_skipped_file_and_lists_the_first_hundred_with_reasons() -> Tested {
    let kit = sandbox()?;
    fs::create_dir_all(kit.notes.join("skip"))?;
    for number in 0..120 {
        fs::write(kit.notes.join(format!("skip/s{number:03}.bin")), "not read")?;
    }
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    let synced = json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    assert_eq!(at(&synced, "/synced/0/skipped"), json!(120));
    let skipped = at(&synced, "/synced/0/skipped_files");
    let listed = skipped.as_array().ok_or("a list of skipped files")?;
    assert_eq!(listed.len(), 100);
    assert_eq!(at(&skipped, "/0/path"), json!("skip/s000.bin"));
    assert_eq!(at(&skipped, "/99/path"), json!("skip/s099.bin"));
    let reason = at(&skipped, "/0/reason").as_str().ok_or("a reason")?.to_owned();
    assert!(reason.contains("is not a format sift reads"), "{reason}");
    let shown = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&shown, "/collections/0/last_sync/skipped_files/0/path"), json!("skip/s000.bin"));
    Ok(())
}
