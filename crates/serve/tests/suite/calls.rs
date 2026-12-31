use std::fmt::Write;
use std::time::Duration;

use serde_json::{Value, json};
use sift_engine::config::Origin;
use sift_testkit::wire::{Fixed, Route, exchange};

use crate::far::remote;
use crate::raw::head;
use crate::rig::{Hosted, Tested, at, json as json_of};

const TEXTS: &str = "expected a text or a list of texts";
const SIZE_RULE: &str = "`size` must be a whole number from 0 to 1000000";

fn refused(call: &str, detail: &str) -> String {
    format!("the {call} request is refused: {detail}")
}

fn assert_refused(cases: &[(&str, &str, String)]) -> Tested {
    let hosted = Hosted::new()?;
    for (call, body, wanted) in cases {
        let (status, answered) = hosted.value(&format!("/v1/{call}"), body)?;
        assert_eq!((status, at(&answered, "/error")), (400, wanted.clone()), "{call} {body}");
    }
    Ok(())
}

#[test]
fn a_search_with_an_unknown_key_a_wrong_type_or_a_value_out_of_bounds_is_refused_with_the_rule() -> Tested {
    assert_refused(&[
        (
            "search",
            "{\"query\": \"x\", \"nope\": 1}",
            refused(
                "search",
                "unknown field `nope`, expected one of `query`, `where`, `collections`, `size`, `compact`, `fields`, \
                 `timed`",
            ),
        ),
        ("search", "{\"query\": 5}", refused("search", &format!("invalid type: integer `5`, {TEXTS}"))),
        ("search", "{\"query\": [\"a\", 5]}", refused("search", "invalid type: number, expected a string")),
        (
            "search",
            "{\"query\": \"x\", \"collections\": {}}",
            refused("search", &format!("invalid type: map, {TEXTS}")),
        ),
        (
            "search",
            "{\"query\": \"x\", \"size\": \"big\"}",
            refused("search", "invalid type: string \"big\", expected u64"),
        ),
        ("search", "{\"query\": \"x\", \"size\": -1}", refused("search", "invalid number")),
        ("search", "{\"query\": \"x\", \"size\": 1.5}", refused("search", "invalid number")),
        ("search", "{\"query\": \"x\", \"size\": 1000001}", SIZE_RULE.to_owned()),
        (
            "search",
            "{\"query\": \"x\", \"deadline_ms\": 5}",
            refused(
                "search",
                "unknown field `deadline_ms`, expected one of `query`, `where`, `collections`, `size`, `compact`, \
                 `fields`, `timed`",
            ),
        ),
    ])
}

#[test]
fn a_read_or_a_sync_with_an_unknown_key_a_wrong_type_or_a_value_out_of_bounds_is_refused_with_the_rule() -> Tested {
    assert_refused(&[
        (
            "read",
            "{\"pointers\": [\"a/b\"], \"query\": \"x\"}",
            refused("read", "unknown field `query`, expected one of `pointers`, `size`, `outline`, `find`, `fields`"),
        ),
        ("read", "{\"pointers\": 5}", refused("read", &format!("invalid type: integer `5`, {TEXTS}"))),
        ("read", "{\"pointers\": \"a\", \"outline\": 1}", refused("read", "invalid type: number, expected a boolean")),
        (
            "read",
            "{\"pointers\": \"a\", \"outline\": true, \"find\": \"x\"}",
            "give `outline` or `find`, not both".to_owned(),
        ),
        ("sync", "{\"wait\": \"words\"}", refused("sync", "unknown field `wait`, expected `collections`")),
        ("sync", "{\"patience_s\": 5}", refused("sync", "unknown field `patience_s`, expected `collections`")),
        ("load", "{\"patience_s\": 86401}", "`patience_s` must be a whole number from 0 to 86400".to_owned()),
    ])
}

#[test]
fn a_call_that_takes_no_keys_or_no_object_or_no_json_is_refused_with_the_rule() -> Tested {
    assert_refused(&[
        ("collections", "{\"x\": 1}", "the collections request holds the unknown key `x`: it takes no keys".to_owned()),
        ("status", "{\"x\": 1}", "the status request holds the unknown key `x`: it takes no keys".to_owned()),
        ("status", "[]", "the status request is not an object".to_owned()),
        ("status", "\"text\"", "the status request is not an object".to_owned()),
        ("search", "[\"wireguard\"]", "the search request is not an object".to_owned()),
        ("search", "null", "the search request is not an object".to_owned()),
        ("search", "{", "the search request is not JSON: EOF while parsing an object at line 1 column 1".to_owned()),
        ("search", "", "give between 1 and 20 phrasings, not 0".to_owned()),
        ("search", "{\"query\": []}", "give between 1 and 20 phrasings, not 0".to_owned()),
    ])
}

#[test]
fn the_bounds_themselves_are_accepted() -> Tested {
    let hosted = Hosted::new()?;
    for (call, body) in [
        ("search", "{\"query\": \"wireguard\", \"size\": 1000000}"),
        ("search", "{\"query\": \"wireguard\", \"size\": 0}"),
        ("search", "{\"query\": [\"wireguard\"], \"collections\": \"alpha\", \"size\": null}"),
        ("search", "{\"query\": \"wireguard\", \"where\": \"  \", \"fields\": \"year\", \"compact\": true}"),
        ("search", "{\"query\": \"wireguard\", \"collections\": null, \"fields\": null}"),
        ("search", "{\"query\": \"wireguard\", \"compact\": null, \"timed\": null, \"where\": null}"),
        ("read", "{\"pointers\": \"alpha/vpn.md\", \"outline\": null, \"find\": null}"),
        ("read", "{\"pointers\": \"alpha/vpn.md\", \"size\": 1000000}"),
        ("sync", "{\"collections\": []}"),
        ("sync", "{\"collections\": \"alpha\"}"),
        ("load", "{\"patience_s\": 86400}"),
        ("load", "{}"),
    ] {
        let (status, answered) = hosted.value(&format!("/v1/{call}"), body)?;
        assert_eq!(status, 200, "{call} {body}: {answered}");
    }
    Ok(())
}

#[test]
fn the_header_that_says_when_a_sync_is_answered_is_taken_for_a_sync_alone_and_refused_when_it_says_neither() -> Tested {
    let hosted = Hosted::new()?;
    let asked = |call: &str, answer: &str| {
        let first = format!("POST /v1/{call} HTTP/1.1");
        let raw = head(&first, &hosted.token, &format!("sift-answer: {answer}\r\nContent-Length: 0\r\n"));
        exchange(&hosted.address, raw.as_bytes())
    };
    for answer in ["done", "0", "86400"] {
        assert_eq!(asked("sync", answer)?.status, 200, "{answer}");
    }
    for answer in ["soon", "-1", "1.5"] {
        let refused = asked("sync", answer)?;
        let said = format!("`sift-answer` is `{answer}`: give whole seconds, or `done`");
        assert_eq!((refused.status, at(&json_of(&refused.body)?, "/error")), (400, said));
    }
    for answer in ["86401", "18446744073709551615"] {
        let refused = asked("sync", answer)?;
        let said = "`sift-answer` must be a whole number from 0 to 86400";
        assert_eq!((refused.status, at(&json_of(&refused.body)?, "/error")), (400, said.to_owned()), "{answer}");
    }
    assert_eq!(asked("collections", "soon")?.status, 200);
    Ok(())
}

#[test]
fn an_empty_or_blank_body_means_an_empty_object() -> Tested {
    let hosted = Hosted::new()?;
    for call in ["collections", "status", "sync"] {
        for body in ["", " ", "\r\n\t "] {
            assert_eq!(hosted.value(&format!("/v1/{call}"), body)?.0, 200, "{call} {body:?}");
        }
    }
    Ok(())
}

#[test]
fn a_read_without_a_size_stops_at_four_thousand_characters_and_points_at_the_rest() -> Tested {
    let hosted = Hosted::new()?;
    let mut long = String::new();
    for line in 0..400 {
        writeln!(long, "line {line:04} of a long note about wireguard")?;
    }
    hosted.rig.folder("alpha", &[("long.md", &long)])?;
    let (_, synced) = hosted.value("/v1/sync", "{\"collections\": [\"alpha\"]}")?;
    assert_eq!(at(&synced, "/synced/0/state"), "done");
    let (_, cut) = hosted.value("/v1/read", "{\"pointers\": \"alpha/long.md\"}")?;
    let text = at(&cut, "/documents/0/text");
    assert_eq!((text.len() <= 4_000, text.len() > 3_000), (true, true), "{}", text.len());
    assert!(at(&cut, "/documents/0/rest").starts_with("alpha/long.md:"), "{cut}");
    let (_, whole) = hosted.value("/v1/read", "{\"pointers\": \"alpha/long.md\", \"size\": 1000000}")?;
    assert_eq!(at(&whole, "/documents/0/text").len(), long.trim_end().len());
    assert_eq!(whole.pointer("/documents/0/rest"), None);
    Ok(())
}

#[test]
fn a_search_answer_names_the_phrasings_only_when_there_are_several() -> Tested {
    let hosted = Hosted::new()?;
    let (_, one) = hosted.value("/v1/search", "{\"query\": [\"wireguard\"]}")?;
    assert_eq!(one.pointer("/hits/0/for"), None);
    let (_, several) = hosted.value("/v1/search", "{\"query\": [\"wireguard\", \"wireguard client\"]}")?;
    let vpn = several
        .pointer("/hits")
        .and_then(Value::as_array)
        .and_then(|hits| hits.iter().find(|hit| at(hit, "/at").starts_with("alpha/vpn.md")));
    assert_eq!(vpn.and_then(|hit| hit.get("for")), Some(&json!([1, 0])));
    Ok(())
}

#[test]
fn a_search_that_asks_for_times_is_told_how_long_each_step_took() -> Tested {
    let hosted = Hosted::new()?;
    let (_, plain) = hosted.value("/v1/search", "{\"query\": \"wireguard\"}")?;
    assert_eq!(plain.get("took_ms"), None);
    let (_, unasked) = hosted.value("/v1/search", "{\"query\": \"wireguard\", \"timed\": false}")?;
    assert_eq!(unasked.get("took_ms"), None);
    let (_, timed) = hosted.value("/v1/search", "{\"query\": \"wireguard\", \"timed\": true}")?;
    let still = json!({"parse": 0.0, "words": 0.0, "encode": 0.0, "vectors": 0.0, "rank": 0.0, "assemble": 0.0});
    assert_eq!(timed.get("took_ms"), Some(&still));
    assert_eq!(timed.pointer("/hits/0/at"), plain.pointer("/hits/0/at"));
    Ok(())
}

#[test]
fn a_document_held_twice_is_one_hit_naming_the_other_place_as_a_copy() -> Tested {
    let hosted = Hosted::new()?;
    let same = "Zebrafish tanks need a heater.";
    hosted.rig.folder("beta", &[("tank/one.md", same), ("tank/two.md", same)])?;
    hosted.value("/v1/sync", "{}")?;
    let (_, found) = hosted.value("/v1/search", "{\"query\": \"zebrafish\"}")?;
    assert_eq!(found.pointer("/hits").and_then(Value::as_array).map(Vec::len), Some(1), "{found}");
    assert_eq!(found.pointer("/hits/0/copies"), Some(&json!(["beta/tank/two.md"])));
    Ok(())
}

#[test]
fn a_door_passes_the_time_of_a_sync_on_to_the_sift_that_serves_the_collection() -> Tested {
    let far = Fixed::start(vec![Route { path: "/v1/sync", status: 200, body: "{\"synced\": []}".to_owned() }])?;
    let address = far.address.clone();
    let hosted = Hosted::over(|config| {
        config.collections.insert("team".to_owned(), Origin::Remote(remote(&address, "tok")));
        config.tuning.door_answer = Duration::from_secs(7);
    })?;
    let body = "{\"collections\": \"team\"}";
    let asked = |answer: &str| {
        let length = format!("{answer}Content-Length: {}\r\n", body.len());
        let raw = head("POST /v1/sync HTTP/1.1", &hosted.token, &length);
        exchange(&hosted.address, format!("{raw}{body}").as_bytes())
    };
    let mut said = Vec::new();
    for answer in ["", "sift-answer: done\r\n", "sift-answer: 3\r\n"] {
        assert_eq!(asked(answer)?.status, 200, "{answer}");
        said.push(far.seen().pop().and_then(|one| one.answer));
    }
    assert_eq!(said, ["7", "done", "3"].map(|one| Some(one.to_owned())));
    Ok(())
}
