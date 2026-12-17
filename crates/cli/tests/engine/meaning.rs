use std::fs;

use serde_json::json;
use sift_testkit::tiny::{Kind, Pooled, write};

use crate::common::{Sandbox, Tested, at, hits, json, refused, sandbox, sift, text};

fn modelled() -> Result<(Sandbox, String), Box<dyn std::error::Error>> {
    let kit = sandbox()?;
    let model = kit.root.join("model");
    write(&model, Kind::Qwen3, Pooled::Last)?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    Ok((kit, text(&model)))
}

#[test]
fn a_model_is_accepted_with_its_width_and_cleared_again() -> Tested {
    let (kit, model) = modelled()?;
    let set = json(&sift(&kit.home, &["model", &model])?)?;
    assert_eq!(at(&set, "/model"), json!(model));
    assert!(
        at(&set, "/width").as_str().is_some_and(|width| width.parse::<u32>().is_ok_and(|width| width > 0)),
        "{set}"
    );
    assert_eq!(at(&set, "/worker"), json!(null));
    let status = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&status, "/model"), json!("not started"));
    let cleared = json(&sift(&kit.home, &["model", "--none"])?)?;
    assert_eq!(at(&cleared, "/model"), json!(null));
    assert_eq!(at(&json(&sift(&kit.home, &["status"])?)?, "/model"), json!("none"));
    Ok(())
}

#[test]
fn a_folder_that_is_no_model_is_refused_with_the_packages_reason_and_changes_nothing() -> Tested {
    let (kit, model) = modelled()?;
    let empty = kit.root.join("empty");
    fs::create_dir_all(&empty)?;
    let (code, said) = refused(&sift(&kit.home, &["model", &text(&empty)])?);
    assert_eq!(code, Some(1));
    assert!(said.starts_with("sift: ") && said.ends_with("config.json is missing"), "{said}");
    assert_eq!(at(&json(&sift(&kit.home, &["status"])?)?, "/model"), json!("none"));
    let (_, absent) = refused(&sift(&kit.home, &["model", &text(&kit.root.join("absent"))])?);
    assert!(absent.starts_with("sift: "), "{absent}");
    sift(&kit.home, &["model", &model])?;
    let again = refused(&sift(&kit.home, &["model", &text(&empty)])?);
    assert_eq!(again.0, Some(1));
    assert_eq!(at(&json(&sift(&kit.home, &["status"])?)?, "/model"), json!("not started"));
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
    assert_eq!(at(&synced, "/synced/0/failed"), json!([]));
    let found = json(&sift(&kit.home, &["search", "basalt cedar", "--size", "1000"])?)?;
    assert_eq!(at(&found, "/partial"), json!(null));
    assert!(hits(&found).iter().any(|at| at.starts_with("notes/harbor.md")), "{found}");
    let status = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&status, "/collections/0/encoded"), passages);
    assert!(at(&status, "/collections/0/encoder").as_str().is_some_and(|encoder| !encoder.is_empty()), "{status}");
    Ok(())
}

#[test]
fn a_sync_that_waits_for_words_only_still_finds_by_words() -> Tested {
    let (kit, model) = modelled()?;
    sift(&kit.home, &["model", &model])?;
    let synced = json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    assert_eq!(at(&synced, "/synced/0/added"), json!(2));
    let found = json(&sift(&kit.home, &["search", "willow"])?)?;
    assert!(hits(&found).iter().any(|at| at.starts_with("notes/valley.md")), "{found}");
    Ok(())
}
