use std::fmt::Write;

use serde_json::{Value, json};
use sift_serve::json::{faulted, object, pretty};

use crate::common::{Hosted, Tested, at, json};

/// The status and the error text of a call to the hosted engine.
fn posted(hosted: &Hosted, call: &str, body: &str) -> Result<(u16, String), Box<dyn std::error::Error>> {
    let answer = hosted.post(&format!("/v1/{call}"), body)?;
    Ok((answer.status, at(&json(&answer.body)?, "/error")))
}

#[test]
fn a_call_with_an_unknown_key_a_wrong_type_or_a_value_out_of_bounds_is_refused_with_the_rule() -> Tested {
    let hosted = Hosted::new()?;
    let cases = [
        (
            "search",
            "{\"query\": \"x\", \"nope\": 1}",
            "the search request holds the unknown key `nope`: the keys are query, where, collections, size, deadline_ms",
        ),
        ("search", "{\"query\": 5}", "`query` must be a text or a list of texts"),
        ("search", "{\"query\": [\"a\", 5]}", "`query` must be a text or a list of texts"),
        ("search", "{\"query\": \"x\", \"collections\": {}}", "`collections` must be a text or a list of texts"),
        ("search", "{\"query\": \"x\", \"size\": \"big\"}", "`size` must be a whole number from 0 to 1000000"),
        ("search", "{\"query\": \"x\", \"size\": -1}", "`size` must be a whole number from 0 to 1000000"),
        ("search", "{\"query\": \"x\", \"size\": 1.5}", "`size` must be a whole number from 0 to 1000000"),
        ("search", "{\"query\": \"x\", \"size\": 1000001}", "`size` must be a whole number from 0 to 1000000"),
        (
            "search",
            "{\"query\": \"x\", \"deadline_ms\": 60001}",
            "`deadline_ms` must be a whole number from 0 to 60000",
        ),
        ("read", "{\"pointers\": [\"a/b\"], \"query\": \"x\"}", "the keys are pointers, size"),
        ("read", "{\"pointers\": 5}", "`pointers` must be a text or a list of texts"),
        ("sync", "{\"wait\": \"later\"}", "`wait` is `later`: give words, meaning or nothing"),
        ("sync", "{\"wait\": 5}", "`wait` must be a text"),
        ("sync", "{\"patience_s\": 86401}", "`patience_s` must be a whole number from 0 to 86400"),
        ("sync", "{\"deadline_ms\": 5}", "the keys are collections, wait, patience_s"),
        ("collections", "{\"x\": 1}", "the collections request holds the unknown key `x`: it takes no keys"),
        ("status", "{\"x\": 1}", "the status request holds the unknown key `x`"),
        ("status", "[]", "the status request is not an object"),
        ("status", "\"text\"", "the status request is not an object"),
        ("search", "{", "the request is not JSON"),
        ("search", "null", "the search request is not an object"),
    ];
    for (call, body, wanted) in cases {
        let (status, said) = posted(&hosted, call, body)?;
        assert_eq!(status, 400, "{call} {body}");
        assert!(said.contains(wanted), "{call} {body} gave `{said}`, which lacks `{wanted}`");
    }
    Ok(())
}

#[test]
fn the_bounds_themselves_are_accepted() -> Tested {
    let hosted = Hosted::new()?;
    for (call, body) in [
        ("search", "{\"query\": \"wireguard\", \"size\": 1000000}"),
        ("search", "{\"query\": \"wireguard\", \"size\": 0}"),
        ("search", "{\"query\": \"wireguard\", \"deadline_ms\": 60000}"),
        ("search", "{\"query\": [\"wireguard\"], \"collections\": \"alpha\", \"deadline_ms\": null, \"size\": null}"),
        ("read", "{\"pointers\": \"alpha/vpn.md\", \"size\": 1000000}"),
        ("sync", "{\"patience_s\": 86400, \"wait\": \"nothing\", \"collections\": []}"),
        ("sync", "{\"patience_s\": 0, \"wait\": \"meaning\"}"),
    ] {
        let (status, said) = posted(&hosted, call, body)?;
        assert_eq!(status, 200, "{call} {body}: {said}");
    }
    Ok(())
}

#[test]
fn an_empty_or_blank_body_means_an_empty_object() -> Tested {
    let hosted = Hosted::new()?;
    for call in ["collections", "status"] {
        for body in ["", " ", "\r\n\t "] {
            assert_eq!(posted(&hosted, call, body)?.0, 200, "{call} `{body:?}`");
        }
    }
    let (status, said) = posted(&hosted, "search", "")?;
    assert_eq!(status, 400, "a search with no query is a refusal, not a crash");
    assert_ne!(said.len(), 0);
    assert_eq!(posted(&hosted, "sync", "")?.0, 200);
    Ok(())
}

#[test]
fn a_read_without_a_size_stops_at_four_thousand_characters_and_points_at_the_rest() -> Tested {
    let hosted = Hosted::new()?;
    let mut long = String::new();
    for line in 0..400 {
        writeln!(long, "line {line:04} of a long note about wireguard")?;
    }
    hosted.site.folder("alpha", &[("long.md", &long)])?;
    let synced = json(&hosted.post("/v1/sync", "{\"collections\": [\"alpha\"]}")?.body)?;
    assert_eq!(at(&synced, "/synced/0/state"), "done");
    let cut = json(&hosted.post("/v1/read", "{\"pointers\": \"alpha/long.md\"}")?.body)?;
    let text = at(&cut, "/documents/0/text");
    assert!(text.len() <= 4_000 && text.len() > 3_000, "{}", text.len());
    assert!(at(&cut, "/documents/0/rest").starts_with("alpha/long.md:"), "{cut}");
    let whole = json(&hosted.post("/v1/read", "{\"pointers\": \"alpha/long.md\", \"size\": 1000000}")?.body)?;
    assert_eq!(at(&whole, "/documents/0/text").len(), long.trim_end().len());
    assert_eq!(whole.pointer("/documents/0/rest"), Some(&Value::Null));
    Ok(())
}

#[test]
fn a_search_answer_and_a_read_answer_have_the_documented_shape() -> Tested {
    let hosted = Hosted::new()?;
    let found = json(&hosted.post("/v1/search", "{\"query\": [\"wireguard\"]}")?.body)?;
    assert_eq!(found.get("partial"), Some(&Value::Null));
    assert_eq!(found.pointer("/omitted/more"), Some(&json!(0)));
    assert!(found.pointer("/omitted/size").is_some_and(Value::is_array));
    assert!(found.pointer("/hits/0/for").is_none(), "one phrasing shows no `for`");
    for key in ["at", "under", "text"] {
        assert!(found.pointer(&format!("/hits/0/{key}")).is_some_and(Value::is_string), "{key}");
    }
    let several = json(&hosted.post("/v1/search", "{\"query\": [\"wireguard\", \"authenticator\"]}")?.body)?;
    assert!(several.pointer("/hits/0/for").is_some_and(Value::is_array), "{several}");
    let state = json(&hosted.post("/v1/status", "")?.body)?;
    for key in ["home", "model", "door", "collections", "remote"] {
        assert!(state.get(key).is_some(), "{key}");
    }
    assert!(state.pointer("/collections/0/stages/0/stage").is_some_and(Value::is_string), "{state}");
    for key in [
        "manifest",
        "segments",
        "dead_passages",
        "encoder",
        "stages",
        "documents",
        "passages",
        "encoded",
        "syncing",
        "source",
    ] {
        assert!(state.pointer(&format!("/collections/0/{key}")).is_some(), "{key}");
    }
    let synced = json(&hosted.post("/v1/sync", "{}")?.body)?;
    for key in [
        "name",
        "state",
        "added",
        "changed",
        "removed",
        "unchanged",
        "skipped",
        "passages",
        "encoded",
        "failed",
        "fault",
        "elapsed_ms",
    ] {
        assert!(synced.pointer(&format!("/synced/0/{key}")).is_some(), "{key}");
    }
    Ok(())
}

#[test]
fn pretty_indents_json_and_hands_anything_else_back_as_text() {
    assert_eq!(pretty(b"{\"a\":[1,2]}"), "{\n  \"a\": [\n    1,\n    2\n  ]\n}");
    assert_eq!(pretty(b"not json"), "not json");
    assert_eq!(pretty(b""), "");
    assert_eq!(pretty(&[0x66, 0xff, 0x6f]), "f\u{fffd}o");
}

#[test]
fn object_prints_text_pairs_with_null_for_a_missing_value() -> Tested {
    let printed = object(&[("name", Some("a \"b\"\n")), ("none", None)]);
    assert_eq!(serde_json::from_str::<Value>(&printed)?, json!({ "name": "a \"b\"\n", "none": null }));
    assert!(printed.contains('\n'), "it is printed over several lines");
    assert_eq!(serde_json::from_str::<Value>(&object(&[]))?, json!({}));
    Ok(())
}

#[test]
fn a_sync_answer_is_faulted_when_a_path_failed_or_a_fault_is_set_and_otherwise_not() {
    let faulted_of = |value: &Value| faulted(value.to_string().as_bytes());
    assert!(faulted_of(&json!({ "synced": [{ "failed": [{ "path": "a", "reason": "r" }], "fault": null }] })));
    assert!(faulted_of(&json!({ "synced": [{ "failed": [], "fault": "meaning: x" }] })));
    assert!(faulted_of(&json!({ "synced": [{ "failed": [] }, { "fault": "late" }] })));
    assert!(!faulted_of(&json!({ "synced": [{ "failed": [], "fault": null }] })));
    assert!(!faulted_of(&json!({ "synced": [] })));
    assert!(!faulted_of(&json!({ "synced": {} })));
    assert!(!faulted_of(&json!({})));
    assert!(!faulted(b"not json"));
    assert!(!faulted(b""));
}

#[test]
fn a_document_held_twice_is_one_hit_naming_the_other_place_as_a_copy() -> Tested {
    let hosted = Hosted::new()?;
    let same = "Zebrafish tanks need a heater.";
    hosted.site.folder("beta", &[("tank/one.md", same), ("tank/two.md", same)])?;
    json(&hosted.post("/v1/sync", "{}")?.body)?;
    let found = json(&hosted.post("/v1/search", "{\"query\": \"zebrafish\"}")?.body)?;
    assert_eq!(found.pointer("/hits").and_then(Value::as_array).map(Vec::len), Some(1), "{found}");
    let copies = found.pointer("/hits/0/copies").and_then(Value::as_array).ok_or("a copies list")?;
    assert_eq!(copies.len(), 1, "{found}");
    Ok(())
}
