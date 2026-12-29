use std::fs;
use std::path::Path;
use std::process::Output;

use serde_json::json;

use crate::meaning::modelled;
use crate::pdf::pdf;
use crate::rig::{Tested, at, command, hits, json, led, pdf_library, quiet, refused, sandbox, sift, text};
use crate::setup::{lines, worded};

pub(crate) const ONE_DOT: &[u8] = b"BM\x3a\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x01\0\0\0\x01\0\0\0\x01\0\x18\0\
\0\0\0\0\x04\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\xff\0\0\0";

fn searched(home: &Path) -> Result<String, Box<dyn std::error::Error>> {
    let found = json(&sift(home, &["search", "amber", "--also", "willow yarrow"])?)?;
    assert_eq!(at(&found, "/partial"), json!(null));
    let pointers = hits(&found);
    assert_eq!(pointers.len(), 2, "{pointers:?}");
    assert!(pointers.iter().any(|at| at.starts_with("notes/harbor.md:")));
    assert!(pointers.iter().any(|at| at.starts_with("notes/valley.md:")));
    Ok(pointers.first().ok_or("no hit")?.clone())
}

#[test]
fn a_folder_is_added_synced_searched_read_counted_and_removed() -> Tested {
    let kit = sandbox()?;
    let added = json(&sift(&kit.home, &["add", "notes", &text(&kit.notes)])?)?;
    let next = json!(format!("{} sync notes", led(&kit.home)));
    assert_eq!((at(&added, "/added"), at(&added, "/next")), (json!("notes"), next));
    let synced = json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    assert_eq!(at(&synced, "/synced/0/added"), json!(2));
    assert_eq!(at(&synced, "/synced/0/failed"), json!(null));
    let listed = json(&sift(&kit.home, &["collections"])?)?;
    assert_eq!(at(&listed, "/collections/0/name"), json!("notes"));
    assert_eq!(at(&listed, "/collections/0/documents"), json!(2));
    let first = searched(&kit.home)?;
    let output = sift(&kit.home, &["read", &first, "notes/none.md:1-2"])?;
    assert_eq!(output.status.code(), Some(1), "a read with a failed pointer exits with one");
    let read: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(at(&read, "/documents/0/at"), json!(first));
    assert_eq!(at(&read, "/failed/0/pointer"), json!("notes/none.md:1-2"));
    let status = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&status, "/home"), json!(text(&kit.home)));
    assert_eq!(at(&status, "/collections/0/passages"), json!(2));
    quiet(&kit.home)?;
    let removed = json(&sift(&kit.home, &["remove", "notes"])?)?;
    assert_eq!(at(&removed, "/store_erased"), json!("now"));
    assert_eq!(at(&json(&sift(&kit.home, &["collections"])?)?, "/collections"), json!([]));
    assert_eq!(fs::read_dir(kit.home.join("stores"))?.count(), 0);
    Ok(())
}

#[test]
fn a_pdf_is_read_searched_by_page_and_its_pages_without_text_are_shown() -> Tested {
    pdf_library()?;
    let kit = sandbox()?;
    let papers = kit.root.join("papers");
    fs::create_dir_all(&papers)?;
    fs::write(papers.join("tide.pdf"), pdf(&[Some("the lighthouse keeper logs the tide")]))?;
    json(&sift(&kit.home, &["add", "papers", &text(&papers)])?)?;
    let synced = json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    assert_eq!((at(&synced, "/synced/0/added"), at(&synced, "/synced/0/failed")), (json!(1), json!(null)));
    let found = json(&sift(&kit.home, &["search", "lighthouse"])?)?;
    assert_eq!((hits(&found), at(&found, "/hits/0/under")), (vec!["papers/tide.pdf:1-1".to_owned()], json!("p1")));
    let status = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&status, "/collections/0/pages_without_text/documents"), json!(0));
    fs::write(papers.join("scan.pdf"), pdf(&[Some("a page with words"), None]))?;
    json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    let scanned = json(&sift(&kit.home, &["status"])?)?;
    let wanted = json!({
        "documents": 1, "pages": 1, "counted_whole": true,
        "listed": [{ "path": "scan.pdf", "pages": 2, "without_text": 1 }]
    });
    assert_eq!(at(&scanned, "/collections/0/pages_without_text"), wanted);
    Ok(())
}

#[test]
fn a_pdf_with_a_page_that_cannot_be_loaded_is_named_by_status_with_the_number_and_the_cause() -> Tested {
    pdf_library()?;
    let kit = sandbox()?;
    let papers = kit.root.join("papers");
    fs::create_dir_all(&papers)?;
    let pages = [Some("the lighthouse keeper logs the tide"), None];
    fs::write(papers.join("whole.pdf"), pdf(&pages))?;
    let torn = String::from_utf8(pdf(&pages))?.replace("6 0 R] /Count", "9 0 R] /Count");
    fs::write(papers.join("torn.pdf"), torn)?;
    json(&sift(&kit.home, &["add", "papers", &text(&papers)])?)?;
    json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    let status = json(&sift(&kit.home, &["status"])?)?;
    let cause = "the PDF library gives no reason";
    let wanted = json!({
        "documents": 1, "pages": 1, "counted_whole": true,
        "listed": [{ "path": "torn.pdf", "pages": 2, "unread": 1, "cause": cause }]
    });
    assert_eq!(at(&status, "/collections/0/pages_unread"), wanted);
    let blank = json!({
        "documents": 1, "pages": 1, "counted_whole": true,
        "listed": [{ "path": "whole.pdf", "pages": 2, "without_text": 1 }]
    });
    assert_eq!(at(&status, "/collections/0/pages_without_text"), blank);
    Ok(())
}

#[test]
fn a_folder_of_pictures_is_counted_as_pages_without_text_and_a_broken_one_is_named() -> Tested {
    let kit = sandbox()?;
    let pictures = kit.root.join("pictures");
    fs::create_dir_all(&pictures)?;
    fs::write(pictures.join("quay.bmp"), ONE_DOT)?;
    fs::write(pictures.join("harbor.PNG"), ONE_DOT)?;
    fs::write(pictures.join("torn.jpg"), "no picture")?;
    json(&sift(&kit.home, &["add", "pictures", &text(&pictures)])?)?;
    let output = sift(&kit.home, &["sync", "--wait", "words"])?;
    assert_eq!(output.status.code(), Some(1), "a sync with a failed file exits with one");
    let synced: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let unread = "is no picture of a format sift reads: PNG, JPEG, GIF, WebP, TIFF or BMP";
    assert_eq!(at(&synced, "/synced/0/failed"), json!([{ "path": "torn.jpg", "reason": unread }]));
    let status = json(&sift(&kit.home, &["status"])?)?;
    let textless = at(&status, "/collections/0/pages_without_text");
    assert_eq!((at(&textless, "/documents"), at(&textless, "/pages")), (json!(2), json!(2)));
    let listed = at(&textless, "/listed");
    for path in ["quay.bmp", "harbor.PNG"] {
        let page = json!({ "path": path, "pages": 1, "without_text": 1 });
        assert!(listed.as_array().is_some_and(|listed| listed.contains(&page)), "{path}: {listed}");
    }
    Ok(())
}

#[test]
fn a_sync_that_waits_for_pages_says_that_no_reading_model_is_set_and_fails_where_one_cannot_start() -> Tested {
    let kit = sandbox()?;
    let pictures = kit.root.join("pictures");
    fs::create_dir_all(&pictures)?;
    fs::write(pictures.join("quay.bmp"), ONE_DOT)?;
    json(&sift(&kit.home, &["add", "pictures", &text(&pictures)])?)?;
    let synced = json(&sift(&kit.home, &["sync", "--wait", "pages"])?)?;
    assert_eq!(at(&synced, "/synced/0/pages/entered_unread"), json!({ "documents": 1, "pages": 1 }));
    assert_eq!(at(&synced, "/synced/0/pages/state"), json!("no reading model is set"));
    let status = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&status, "/collections/0/pages/state"), json!("no reading model is set"));
    assert_eq!(at(&status, "/reader"), json!("none"));
    let settings = kit.home.join("sift.toml");
    let named = format!(
        "{}
[reader]
package = '{}'
",
        fs::read_to_string(&settings)?,
        text(&kit.notes)
    );
    fs::write(&settings, named)?;
    let output = sift(&kit.home, &["sync", "--wait", "pages"])?;
    assert_eq!(output.status.code(), Some(1), "pages that were waited for and not read are a failure");
    let ended: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let (state, fault) = (at(&ended, "/synced/0/pages/why"), at(&ended, "/synced/0/fault"));
    assert_eq!(fault, json!(format!("pages: {}", state.as_str().unwrap_or_default())));
    assert_eq!(at(&ended, "/synced/0/pages/entered_unread/pages"), json!(1));
    let kept = json(&sift(&kit.home, &["sync", "--wait", "meaning"])?)?;
    assert_eq!(at(&kept, "/synced/0/fault"), json!(null));
    Ok(())
}

#[test]
fn a_search_of_a_collection_not_yet_synced_says_it_holds_nothing_yet() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    let before = json(&sift(&kit.home, &["search", "amber"])?)?;
    assert_eq!(hits(&before), Vec::<String>::new());
    assert_eq!(at(&before, "/partial"), json!("notes holds nothing yet: sync fills it"));
    json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    let after = json(&sift(&kit.home, &["search", "amber"])?)?;
    assert_eq!(at(&after, "/partial"), json!(null));
    assert!(hits(&after).iter().any(|at| at.contains("harbor.md")), "{after}");
    Ok(())
}

#[test]
fn a_command_that_cannot_run_says_why_and_exits_with_one() -> Tested {
    let kit = sandbox()?;
    let (home, notes) = (&kit.home, text(&kit.notes));
    sift(home, &["add", "notes", &notes])?;
    let sentence = |arguments: &[&str]| Ok::<_, std::io::Error>(refused(&sift(home, arguments)?));
    let existing = sentence(&["add", "notes", &notes])?;
    assert_eq!(existing.0, Some(1));
    assert!(existing.1.starts_with("sift: a collection `notes` exists already"), "{}", existing.1);
    let absent = text(&kit.root.join("absent"));
    let missing = sentence(&["add", "gone", &absent])?;
    assert!(missing.1.starts_with("sift: ") && missing.1.contains("absent"), "{}", missing.1);
    let file = text(&kit.notes.join("harbor.md"));
    assert_eq!(sentence(&["add", "flat", &file])?.0, Some(1));
    let bad = sentence(&["add", "Bad Name", &notes])?;
    assert!(bad.1.starts_with("sift: `Bad Name` cannot name a collection"), "{}", bad.1);
    let neither = "sift: give a FOLDER, or --remote HOST:PORT with --token TOKEN";
    assert_eq!(sentence(&["add", "empty"])?, (Some(1), neither.to_owned()));
    let unknown = sentence(&["remove", "ghost"])?;
    assert_eq!(unknown, (Some(1), "sift: there is no collection `ghost`".to_owned()));
    let elsewhere = sentence(&["search", "amber", "--in", "ghost"])?;
    assert_eq!(elsewhere.0, Some(1));
    assert!(elsewhere.1.contains("ghost"), "{}", elsewhere.1);
    let listed = json(&sift(home, &["collections"])?)?;
    assert_eq!(at(&listed, "/collections/0/name"), json!("notes"));
    Ok(())
}

#[test]
fn a_folder_that_is_no_home_is_refused_and_left_untouched() -> Tested {
    let kit = sandbox()?;
    let foreign = kit.root.join("foreign");
    fs::create_dir_all(&foreign)?;
    fs::write(foreign.join("diary.txt"), "mine")?;
    let output = command(Some(&foreign), &["collections"]).output()?;
    let (code, said) = refused(&output);
    assert_eq!(code, Some(1));
    assert!(said.starts_with("sift: ") && said.contains("diary.txt") && said.contains("no sift 4 home"), "{said}");
    let mut left: Vec<String> = fs::read_dir(&foreign)?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect::<Result<_, std::io::Error>>()?;
    left.sort();
    assert_eq!(left, ["diary.txt"]);
    Ok(())
}

#[test]
fn a_sync_with_a_document_that_failed_prints_the_report_and_exits_with_one() -> Tested {
    let kit = sandbox()?;
    fs::write(kit.notes.join("items.jsonl"), "{\"id\": \"R-1\", \"text\": \"quartz\"}\nbroken\n")?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    let output = sift(&kit.home, &["sync", "--wait", "words"])?;
    assert_eq!(output.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(at(&report, "/synced/0/failed/0/path"), json!("items.jsonl"));
    assert_eq!(at(&report, "/synced/0/added"), json!(3));
    Ok(())
}

#[test]
fn a_home_is_set_up_given_a_first_folder_and_answers_a_search_by_the_calls_that_setup_names() -> Tested {
    let kit = sandbox()?;
    worded(&kit)?;
    let next =
        |output: &Output| Ok::<_, Box<dyn std::error::Error>>(lines(output)?.pop().map(|last| at(&last, "/next")));
    let first = sift(&kit.home, &["setup", "--device", "cpu"])?;
    let begin = led(&kit.home);
    assert_eq!(next(&first)?, Some(json!(format!("{begin} add NAME FOLDER"))));
    json(&sift(&kit.home, &["add", "notes", &text(&kit.notes)])?)?;
    let second = sift(&kit.home, &["setup"])?;
    assert_eq!((next(&second)?, second.status.code()), (Some(json!(format!("{begin} sync"))), Some(0)));
    json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    assert_eq!(next(&sift(&kit.home, &["setup"])?)?, Some(json!(null)));
    assert_eq!(hits(&json(&sift(&kit.home, &["search", "basalt"])?)?), ["notes/harbor.md:1-3"]);
    Ok(())
}

#[test]
fn a_sync_with_a_model_encodes_every_passage_and_a_search_answers_by_meaning() -> Tested {
    let (kit, model) = modelled()?;
    sift(&kit.home, &["model", &model])?;
    let synced = json(&sift(&kit.home, &["sync"])?)?;
    let passages = at(&synced, "/synced/0/passages");
    assert!(passages.as_u64().is_some_and(|count| count >= 2), "{synced}");
    assert_eq!(at(&synced, "/synced/0/encoded"), passages);
    assert_eq!(at(&synced, "/synced/0/failed"), json!(null));
    let found = json(&sift(&kit.home, &["search", "basalt cedar", "--size", "1000"])?)?;
    assert_eq!(at(&found, "/partial"), json!(null));
    assert!(hits(&found).iter().any(|at| at.starts_with("notes/harbor.md")), "{found}");
    let status = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&status, "/collections/0/encoded"), passages);
    assert!(at(&status, "/collections/0/encoder").as_str().is_some_and(|encoder| !encoder.is_empty()), "{status}");
    Ok(())
}
