use std::fs;

use serde_json::{Value, json};

use crate::rig::{Tested, at, json, quiet, refused, sandbox, sift, text};

fn keys(value: &Value) -> Vec<String> {
    let mut keys: Vec<String> = value.as_object().map_or_else(Vec::new, |object| object.keys().cloned().collect());
    keys.sort_unstable();
    keys
}

fn added(home: &std::path::Path, name: &str) -> Result<(String, Value), Box<dyn std::error::Error>> {
    let output = sift(home, &["token", "add", name, "--collection", "notes", "--sync"])?;
    let value = json(&output)?;
    let secret = at(&value, "/token").as_str().ok_or("a token")?.to_owned();
    Ok((secret, value))
}

#[test]
fn a_token_is_listed_with_its_name_collections_and_rights_and_never_its_text() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    sift(&kit.home, &["sync", "--wait", "words"])?;
    quiet(&kit.home)?;
    let (secret, granted) = added(&kit.home, "reader")?;
    assert_eq!(secret.len(), 48);
    assert_eq!(secret.bytes().filter(|byte| !byte.is_ascii_hexdigit()).count(), 0, "{secret}");
    assert_eq!(at(&granted, "/name"), json!("reader"));
    assert_eq!(at(&granted, "/collections"), json!(["notes"]));
    assert_eq!(at(&granted, "/rights"), json!(["search", "read", "sync"]));
    let listed_output = sift(&kit.home, &["token", "list"])?;
    let listed_text = String::from_utf8_lossy(&listed_output.stdout);
    assert!(!listed_text.contains(&secret), "{listed_text}");
    let listed = json(&listed_output)?;
    let one = listed.pointer("/tokens/0").cloned().ok_or("a listed token")?;
    assert_eq!(at(&one, "/name"), json!("reader"));
    assert_eq!(at(&one, "/collections"), json!(["notes"]));
    assert_eq!(at(&one, "/rights"), json!(["search", "read", "sync"]));
    assert_eq!(keys(&one), ["collections", "name", "rights"]);
    let stored = fs::read_to_string(kit.home.join("tokens.json"))?;
    assert!(!stored.contains(&secret), "{stored}");
    assert!(stored.contains("salt") && stored.contains("hash"), "{stored}");
    quiet(&kit.home)?;
    Ok(())
}

#[test]
fn withdrawing_a_token_removes_it_from_the_listing_and_refuses_it_again() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    sift(&kit.home, &["token", "add", "reader", "notes"])?;
    let withdrawn = json(&sift(&kit.home, &["token", "withdraw", "reader"])?)?;
    assert_eq!(at(&withdrawn, "/withdrawn"), json!("reader"));
    let empty = json(&sift(&kit.home, &["token", "list"])?)?;
    assert_eq!(at(&empty, "/tokens"), json!([]));
    let again = refused(&sift(&kit.home, &["token", "withdraw", "reader"])?);
    assert_eq!(again, (Some(1), "sift: there is no token `reader`".to_owned()));
    quiet(&kit.home)?;
    Ok(())
}

#[test]
fn a_token_for_a_collection_that_does_not_exist_or_with_a_bad_name_is_refused() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    let unknown = refused(&sift(&kit.home, &["token", "add", "reader", "--collection", "ghost"])?);
    assert_eq!(unknown.0, Some(1));
    assert_eq!(unknown.1, "sift: there is no collection `ghost`: the collections are notes");
    let bad = refused(&sift(&kit.home, &["token", "add", "Bad Name", "--collection", "notes"])?);
    assert_eq!(bad.0, Some(1));
    assert!(bad.1.contains("cannot name a token"), "{bad:?}");
    let taken = json(&sift(&kit.home, &["token", "add", "reader", "notes"])?)?;
    assert_eq!(at(&taken, "/collections"), json!(["notes"]));
    let twice = refused(&sift(&kit.home, &["token", "add", "reader", "--in", "notes"])?);
    assert_eq!(twice.0, Some(1));
    assert!(twice.1.contains("exists already"), "{twice:?}");
    quiet(&kit.home)?;
    Ok(())
}

#[test]
fn a_collection_given_twice_is_kept_once_and_a_removed_collection_takes_its_tokens_reach_with_it() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    sift(&kit.home, &["add", "other", &text(&kit.notes)])?;
    let twice = json(&sift(&kit.home, &["token", "add", "reader", "notes", "--collection", "notes"])?)?;
    assert_eq!(at(&twice, "/collections"), json!(["notes"]));
    let both = json(&sift(&kit.home, &["token", "add", "wide", "other", "notes"])?)?;
    assert_eq!(at(&both, "/collections"), json!(["notes", "other"]));
    let removed = json(&sift(&kit.home, &["remove", "notes"])?)?;
    assert_eq!(at(&removed, "/removed"), json!("notes"));
    let left = json(&sift(&kit.home, &["token", "list"])?)?;
    assert_eq!(
        at(&left, "/tokens"),
        json!([{ "name": "wide", "collections": ["other"], "rights": ["search", "read"] }])
    );
    quiet(&kit.home)?;
    Ok(())
}
