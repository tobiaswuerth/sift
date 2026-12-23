use serde_json::json;
use sift_engine::call::{Call, Searched};
use sift_engine::config::{Origin, Remote, Secret};
use sift_engine::fault::Fault;
use sift_engine::reply::Reply;

use crate::far::{read_call, searching, sync_call, through};
use crate::mcp::{message, session};
use crate::raw::head;
use crate::rig::{Hosted, Tested, door_of};

const MEGABYTE: usize = 1 << 20;
const MISSING_TOKEN: &str = "the token is missing or wrong: send Authorization: Bearer TOKEN";

#[test]
fn mcp_initialize_echoes_the_latest_version() -> Tested {
    let lines = [message(1, "initialize", &json!({ "protocolVersion": "2026-07-28" }))];
    let messages = session(&lines)?;
    let version = messages.first().and_then(|one| one.pointer("/result/protocolVersion")).cloned();
    assert_eq!(version, Some(json!("2026-07-28")));
    Ok(())
}

#[test]
fn an_mcp_partial_line_is_answered_as_a_parse_error() -> Tested {
    let messages = session(&["{\"jsonrpc\":\"2.0\",\"id\":1,".to_owned()])?;
    let [only] = messages.as_slice() else { return Err(format!("{messages:?}").into()) };
    assert_eq!(only.get("id"), Some(&json!(null)));
    assert_eq!(only.pointer("/error/code"), Some(&json!(-32_700)));
    let said = only.pointer("/error/message").and_then(|value| value.as_str()).unwrap_or_default();
    assert!(said.starts_with("Parse error: the line is not JSON: EOF while parsing"), "{said}");
    Ok(())
}

#[test]
fn an_mcp_reused_id_answers_every_call_with_it() -> Tested {
    let ping = message(1, "ping", &json!(null));
    let messages = session(&[ping.clone(), ping])?;
    let wanted = json!({ "jsonrpc": "2.0", "id": 1, "result": {} });
    assert_eq!(messages, [wanted.clone(), wanted]);
    Ok(())
}

#[test]
fn a_wrong_token_is_401_before_the_body_is_read() -> Tested {
    let hosted = Hosted::new()?;
    let too_big = head("POST /v1/search HTTP/1.1", "wrong", &format!("Content-Length: {}\r\n", MEGABYTE + 1));
    let cut = head("POST /v1/status HTTP/1.1", "wrong", "Content-Length: 10\r\n\r\nshort");
    for raw in [too_big, cut] {
        let answered = sift_testkit::wire::exchange(&hosted.address, raw.as_bytes())?;
        assert_eq!(
            (answered.status, serde_json::from_slice::<serde_json::Value>(&answered.body)?.pointer("/error")),
            (401, Some(&json!(MISSING_TOKEN))),
            "{raw}"
        );
    }
    Ok(())
}

#[test]
fn an_empty_reply_to_each_call_is_refused_naming_its_field() -> Tested {
    let cases: [(&str, Call, &str); 5] = [
        ("/v1/search", searching(), "hits"),
        ("/v1/read", read_call(), "documents"),
        ("/v1/sync", sync_call(), "synced"),
        ("/v1/collections", Call::Collections, "collections"),
        ("/v1/status", Call::Status, "home"),
    ];
    for (path, call, field) in cases {
        let said = format!("the answer is not the JSON expected: missing field `{field}` at line 1 column 2");
        assert_eq!(through(path, 200, "{}", &call)?, Err(Fault::Failed(said)), "{path}");
    }
    Ok(())
}

#[test]
fn a_search_answered_with_another_calls_body_is_refused() -> Tested {
    let refused = through("/v1/search", 200, r#"{"stopping":true}"#, &searching())?;
    let said = "the answer is not the JSON expected: missing field `hits` at line 1 column 17".to_owned();
    assert_eq!(refused, Err(Fault::Failed(said)));
    Ok(())
}

#[test]
fn an_error_status_without_a_reason_is_refused_with_a_word() -> Tested {
    for body in ["{}", "", " \n"] {
        let said = "the remote engine answered status 500 with no reason".to_owned();
        assert_eq!(through("/v1/search", 500, body, &searching())?, Err(Fault::Failed(said)), "{body:?}");
    }
    let said = "the remote engine answered status 400 with no reason".to_owned();
    assert_eq!(through("/v1/search", 400, "", &searching())?, Err(Fault::Misasked(said)));
    Ok(())
}

#[test]
fn a_remote_that_points_at_the_engine_itself_is_bounded() -> Tested {
    let hosted = Hosted::new()?;
    let (address, token) = door_of(&hosted.rig.home)?;
    let remote = Remote { address, token: Secret::new(token), collection: "loop".to_owned(), certificate: None };
    let mut config = hosted.rig.home.read()?;
    config.collections.insert("loop".to_owned(), Origin::Remote(remote));
    hosted.rig.home.write(&config)?;
    let call = Call::Search(Searched {
        queries: vec!["wireguard".to_owned()],
        filter: None,
        collections: vec!["loop".to_owned()],
        size: 4_000,
        compact: false,
        fields: Vec::new(),
        deadline: None,
        timed: false,
    });
    let reply = hosted.engine.call(&call)?;
    let Reply::Answer(answer) = reply else { return Err("no answer".into()) };
    assert!(answer.partial.as_deref().is_some_and(|note| note.contains("loop was left out")), "{answer:?}");
    Ok(())
}
