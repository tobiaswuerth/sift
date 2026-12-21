use serde_json::{Value, json};
use sift_engine::access::{Credential, Rights};
use sift_engine::tokens;
use sift_testkit::wire::{Response, free_address, request};

use crate::rig::{Hosted, Tested, at, json};

const MISSING_TOKEN: &str = "the token is missing or wrong: send Authorization: Bearer TOKEN";

fn granted(hosted: &Hosted, name: &str, collections: &[&str], rights: Rights, secret: &str) -> Tested {
    let collections = collections.iter().map(|one| (*one).to_owned()).collect();
    let token = Credential::sealed(collections, rights, "salt".to_owned(), secret);
    tokens::add(&hosted.rig.home, name, token)?;
    Ok(())
}

fn called(address: &str, path: &str, secret: &str, body: &str) -> Result<Response, Box<dyn std::error::Error>> {
    Ok(request(address, path, Some(secret), body)?)
}

fn names(value: &Value, pointer: &str) -> Vec<String> {
    let items = value.pointer(pointer).and_then(Value::as_array).cloned().unwrap_or_default();
    items.iter().filter_map(|one| one.pointer("/name").and_then(Value::as_str)).map(str::to_owned).collect()
}

fn hits_of(answer: &Value) -> Vec<String> {
    answer
        .pointer("/hits")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|hit| hit.pointer("/at").and_then(Value::as_str).map(str::to_owned))
        .collect()
}

#[test]
fn a_named_token_reaches_only_its_collections_in_search_read_and_collections() -> Tested {
    let address = free_address()?;
    let wanted = address.clone();
    let hosted = Hosted::over(|config| {
        config.listen = Some(wanted);
    })?;
    granted(&hosted, "reader", &["alpha"], Rights::default(), "reader-secret")?;
    let collected = called(&address, "/v1/collections", "reader-secret", "{}")?;
    assert_eq!(collected.status, 200);
    assert_eq!(names(&json(&collected.body)?, "/collections"), ["alpha"]);
    let found = called(&address, "/v1/search", "reader-secret", r#"{"query":"wireguard"}"#)?;
    assert_eq!(found.status, 200);
    let hits = hits_of(&json(&found.body)?);
    assert_eq!(hits, ["alpha/vpn.md:1-7"]);
    let refused_search =
        called(&address, "/v1/search", "reader-secret", r#"{"query":"wireguard","collections":["beta"]}"#)?;
    assert_eq!(refused_search.status, 400);
    assert_eq!(at(&json(&refused_search.body)?, "/error"), "there is no collection `beta`: the collections are alpha");
    let operator = called(&address, "/v1/status", "reader-secret", "{}")?;
    assert_eq!(operator.status, 400);
    assert_eq!(
        at(&json(&operator.body)?, "/error"),
        "this token reaches search, read, collections and sync only, not status"
    );
    Ok(())
}

#[test]
fn a_named_token_reads_only_its_collections_and_an_unreachable_one_looks_absent() -> Tested {
    let address = free_address()?;
    let wanted = address.clone();
    let hosted = Hosted::over(|config| {
        config.listen = Some(wanted);
    })?;
    granted(&hosted, "reader", &["alpha"], Rights::default(), "reader-secret")?;
    let beta = called(&address, "/v1/read", "reader-secret", r#"{"pointers":["beta/keys/rotate.txt"]}"#)?;
    let ghost = called(&address, "/v1/read", "reader-secret", r#"{"pointers":["gamma/keys/rotate.txt"]}"#)?;
    assert_eq!((beta.status, ghost.status), (200, 200));
    let beta_body = json(&beta.body)?;
    let ghost_body = json(&ghost.body)?;
    assert_eq!(at(&beta_body, "/failed/0/reason"), at(&ghost_body, "/failed/0/reason").replace("gamma/", "beta/"));
    assert_eq!(beta_body.get("documents"), Some(&json!([])));
    let alpha = called(&address, "/v1/read", "reader-secret", r#"{"pointers":["alpha/vpn.md"]}"#)?;
    assert_eq!(alpha.status, 200);
    assert_eq!(json(&alpha.body)?.get("documents").and_then(Value::as_array).map(Vec::len), Some(1));
    Ok(())
}

#[test]
fn a_named_token_syncs_only_with_its_right_and_only_its_collections() -> Tested {
    let address = free_address()?;
    let wanted = address.clone();
    let hosted = Hosted::over(|config| {
        config.listen = Some(wanted);
    })?;
    granted(&hosted, "reader", &["alpha"], Rights::default(), "reader-secret")?;
    granted(&hosted, "syncer", &["beta"], Rights { sync: true }, "syncer-secret")?;
    let no_right = called(&address, "/v1/sync", "reader-secret", r#"{"wait":"nothing"}"#)?;
    assert_eq!(no_right.status, 400);
    assert_eq!(at(&json(&no_right.body)?, "/error"), "this token may search and read its collections but may not sync");
    let synced = called(&address, "/v1/sync", "syncer-secret", r#"{"wait":"nothing"}"#)?;
    assert_eq!(synced.status, 200);
    assert_eq!(names(&json(&synced.body)?, "/synced"), ["beta"]);
    let out_of_reach = called(&address, "/v1/sync", "syncer-secret", r#"{"collections":["alpha"],"wait":"nothing"}"#)?;
    assert_eq!(out_of_reach.status, 400);
    assert_eq!(at(&json(&out_of_reach.body)?, "/error"), "there is no collection `alpha`: the collections are beta");
    Ok(())
}

#[test]
fn a_withdrawn_token_is_refused_on_its_next_call_without_a_restart() -> Tested {
    let address = free_address()?;
    let wanted = address.clone();
    let hosted = Hosted::over(|config| {
        config.listen = Some(wanted);
    })?;
    granted(&hosted, "temp", &["alpha"], Rights::default(), "temp-secret")?;
    let before = called(&address, "/v1/collections", "temp-secret", "{}")?;
    assert_eq!(before.status, 200);
    tokens::withdraw(&hosted.rig.home, "temp")?;
    let after = called(&address, "/v1/collections", "temp-secret", "{}")?;
    assert_eq!(after.status, 401);
    assert_eq!(at(&json(&after.body)?, "/error"), MISSING_TOKEN);
    Ok(())
}

#[test]
fn a_broken_tokens_file_is_reported_to_a_network_caller() -> Tested {
    let address = free_address()?;
    let wanted = address.clone();
    let hosted = Hosted::over(|config| {
        config.listen = Some(wanted);
    })?;
    hosted.rig.home.put(tokens::TOKENS_FILE, b"not json")?;
    let answer = called(&address, "/v1/collections", "any-secret", "{}")?;
    assert_eq!(answer.status, 400);
    let reason = at(&json(&answer.body)?, "/error");
    assert!(reason.contains("tokens.json"), "{reason}");
    Ok(())
}

#[test]
fn a_wrong_token_is_refused_like_a_missing_one_before_the_body_is_read() -> Tested {
    let address = free_address()?;
    let wanted = address.clone();
    let hosted = Hosted::over(|config| {
        config.listen = Some(wanted);
    })?;
    granted(&hosted, "reader", &["alpha"], Rights::default(), "right-secret")?;
    let wrong = called(&address, "/v1/collections", "wrong-secret", "{}")?;
    assert_eq!(wrong.status, 401);
    assert_eq!(at(&json(&wrong.body)?, "/error"), MISSING_TOKEN);
    let missing = called(&address, "/v1/collections", "", "{}")?;
    assert_eq!(missing.status, 401);
    assert_eq!(at(&json(&missing.body)?, "/error"), MISSING_TOKEN);
    Ok(())
}
