use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

use sift_core::held::Asker;
use sift_engine::access::Rights;
use sift_engine::call::{AnswerTime, Call, Reading, Searched, Syncing, View};
use sift_engine::config::{Config, Origin, Remote, Secret};
use sift_engine::far::{CallWait, Far};
use sift_engine::fault::Fault;
use sift_engine::reply::{Documents, Reply};
use sift_search::answer::Answer;
use sift_serve::wire::printed::shown;
use sift_testkit::listen::Acceptor;
use sift_testkit::wire::{Canned, Fixed, Route};

use crate::rig::{Given, Hosted, Rig, Tested, far, granted};

pub(crate) const PATIENCE: Duration = Duration::from_secs(5);
const BRIEF: Duration = Duration::from_millis(200);

pub(crate) fn remote(address: &str, token: &str) -> Remote {
    Remote { address: address.to_owned(), token: Secret::new(token), collection: "docs".to_owned(), certificate: None }
}

pub(crate) fn searching() -> Call {
    Call::Search(searched())
}

pub(crate) fn searched() -> Searched {
    Searched {
        queries: vec!["wireguard".to_owned()],
        filter: None,
        collections: vec!["docs".to_owned()],
        size: 4_000,
        compact: false,
        fields: Vec::new(),
        timed: false,
    }
}

pub(crate) fn route(path: &'static str, status: u16, body: &str) -> Route {
    Route { path, status, body: body.to_owned() }
}

pub(crate) fn through(
    path: &'static str,
    status: u16,
    body: &str,
    call: &Call,
) -> Result<Result<Reply, Fault>, std::io::Error> {
    let server = Fixed::start(vec![route(path, status, body)])?;
    Ok(far().call(&remote(&server.address, "tok"), call, CallWait::Within(PATIENCE), &Asker::default()))
}

pub(crate) fn reading(shape: View) -> Call {
    Call::Read(Reading { pointers: vec!["docs/a.md".to_owned()], size: 100, shape, fields: Vec::new() })
}

pub(crate) fn read_call() -> Call {
    reading(View::Lines)
}

pub(crate) const fn syncing(answer: Option<AnswerTime>) -> Call {
    Call::Sync(Syncing { collections: Vec::new(), answer })
}

pub(crate) const fn sync_call() -> Call {
    syncing(Some(AnswerTime::OnceDone))
}

pub(crate) const fn path_of(call: &Call) -> &'static str {
    match call {
        Call::Search(_) => "/v1/search",
        Call::Read(_) => "/v1/read",
        Call::Collections => "/v1/collections",
        Call::Sync(_) => "/v1/sync",
        Call::Load(_) => "/v1/load",
        Call::Status => "/v1/status",
        Call::Stop => "/v1/stop",
    }
}

#[test]
fn an_error_status_comes_back_as_the_fault_its_code_stands_for() -> Tested {
    let refused = through("/v1/search", 400, r#"{"error": "give a query"}"#, &searching())?;
    assert_eq!(refused, Err(Fault::Misasked("give a query".to_owned())));
    let unauthorized = through("/v1/search", 401, r#"{"error": "the token is wrong"}"#, &searching())?;
    assert_eq!(unauthorized, Err(Fault::Refused("the token is wrong".to_owned())));
    for (code, page) in [(400, "<p>bad gateway name</p>"), (404, "<p>nobody lives here</p>")] {
        assert_eq!(through("/v1/search", code, page, &searching())?, Err(Fault::Refused(page.to_owned())));
    }
    let gateway = through("/v1/search", 502, r#"{"error": "it is down"}"#, &searching())?;
    assert_eq!(gateway, Err(Fault::Unreachable("it is down".to_owned())));
    let failed = through("/v1/search", 500, "the disk is full", &searching())?;
    assert_eq!(failed, Err(Fault::Failed("the disk is full".to_owned())));
    let silent = through("/v1/search", 200, "not json", &searching())?;
    let Err(Fault::Failed(said)) = silent else { return Err(format!("{silent:?}").into()) };
    assert!(said.starts_with("the answer is not the JSON expected: "), "{said}");
    Ok(())
}

#[test]
fn a_reason_is_what_the_peer_said_cut_short_where_it_is_long() -> Tested {
    let told = |body: &str| through("/v1/search", 500, body, &searching());
    let failed = |reason: &str| Err(Fault::Failed(reason.to_owned()));
    let wordless = "the remote engine answered status 500 with no reason";
    let foreign = r#"{"message": "no upstream"}"#;
    assert_eq!([told("")?, told(" {} ")?, told(foreign)?], [failed(wordless), failed(wordless), failed(foreign)]);
    let said = |length: usize| format!("{{\"error\": \"{}\"}}", "é".repeat(length));
    assert_eq!(told(&said(1_000))?, failed(&"é".repeat(1_000)));
    assert_eq!(told(&said(1_001))?, failed(&format!("{}…", "é".repeat(1_000))));
    assert_eq!(told(&"é".repeat(200))?, failed(&"é".repeat(200)));
    assert_eq!(told(&"é".repeat(201))?, failed(&format!("{}…", "é".repeat(200))));
    Ok(())
}

#[test]
fn a_call_past_what_a_door_takes_is_refused_before_it_is_sent() -> Tested {
    let server = Fixed::start(vec![route("/v1/read", 200, r#"{"documents": []}"#)])?;
    let asked = |length: usize| {
        let pointers = vec!["a".repeat(length)];
        let call = Call::Read(Reading { pointers, size: 100, shape: View::Lines, fields: Vec::new() });
        far().call(&remote(&server.address, "tok"), &call, CallWait::Within(PATIENCE), &Asker::default())
    };
    let around = r#"{"fields":[],"find":null,"outline":false,"pointers":[""],"size":100}"#.len();
    let most = (1_usize << 20).saturating_sub(around);
    assert_eq!(asked(most), Ok(Reply::Documents(Documents::default())));
    let said = "the call holds 1048577 bytes, and a door takes at most 1 MiB: ask for less in one call";
    assert_eq!(asked(most.saturating_add(1)), Err(Fault::Misasked(said.to_owned())));
    assert_eq!(server.seen().len(), 1);
    Ok(())
}

#[test]
fn a_call_is_sent_to_the_path_of_its_name_with_the_token_and_its_json() -> Tested {
    let server = Fixed::start(vec![route("/v1/search", 200, r#"{"hits": []}"#)])?;
    let call = far().call(&remote(&server.address, "tok"), &searching(), CallWait::Within(PATIENCE), &Asker::default());
    assert_eq!(call, Ok(Reply::Answer(Answer::default())));
    let seen = server.seen();
    let body = serde_json::from_str::<serde_json::Value>(&seen.first().map_or_default(|one| one.body.clone()))?;
    assert_eq!(
        (seen.len(), seen.first().map(|one| (one.path.as_str(), one.bearer.as_str()))),
        (1, Some(("/v1/search", "tok")))
    );
    assert_eq!(
        body,
        serde_json::json!({
            "query": ["wireguard"], "where": null, "collections": ["docs"], "size": 4000, "compact": false,
            "fields": []
        })
    );
    Ok(())
}

#[test]
fn every_call_is_written_as_the_json_the_door_reads() -> Tested {
    let server = Fixed::start(vec![
        route("/v1/read", 200, r#"{"documents": []}"#),
        route("/v1/sync", 200, r#"{"synced": []}"#),
        route("/v1/collections", 200, r#"{"collections": []}"#),
        route("/v1/load", 200, "{}"),
        route("/v1/search", 200, r#"{"hits": []}"#),
    ])?;
    let door = remote(&server.address, "tok");
    let calls = [
        reading(View::Find("gull".to_owned())),
        reading(View::Outline),
        sync_call(),
        Call::Collections,
        Call::Load(Duration::from_secs(5)),
        Call::Search(searched()),
    ];
    for call in calls {
        far().call(&door, &call, CallWait::Within(PATIENCE), &Asker::default())?;
    }
    let bodies: Vec<String> = server.seen().into_iter().map(|one| one.body).collect();
    assert_eq!(
        bodies,
        [
            r#"{"pointers":["docs/a.md"],"size":100,"outline":false,"find":"gull","fields":[]}"#,
            r#"{"pointers":["docs/a.md"],"size":100,"outline":true,"find":null,"fields":[]}"#,
            r#"{"collections":[]}"#,
            "{}",
            r#"{"patience_s":5}"#,
            r#"{"query":["wireguard"],"where":null,"collections":["docs"],"size":4000,"compact":false,"fields":[]}"#,
        ]
    );
    Ok(())
}

#[test]
fn a_call_is_written_with_everything_it_asks_for() -> Tested {
    let server = Fixed::start(vec![
        route("/v1/read", 200, r#"{"documents": []}"#),
        route("/v1/sync", 200, r#"{"synced": []}"#),
        route("/v1/search", 200, r#"{"hits": []}"#),
    ])?;
    let (year, docs) = (|| vec!["year".to_owned()], || vec!["docs".to_owned()]);
    let filter = Some("year >= 2024".to_owned());
    let calls = [
        Call::Search(Searched { filter, compact: true, fields: year(), timed: true, ..searched() }),
        Call::Read(Reading { pointers: vec!["docs/a.md".to_owned()], size: 100, shape: View::Lines, fields: year() }),
        Call::Sync(Syncing { collections: docs(), answer: None }),
    ];
    for call in calls {
        far().call(&remote(&server.address, "tok"), &call, CallWait::Within(PATIENCE), &Asker::default())?;
    }
    let bodies: Vec<String> = server.seen().into_iter().map(|one| one.body).collect();
    assert_eq!(
        bodies,
        [
            r#"{"query":["wireguard"],"where":"year >= 2024","collections":["docs"],"size":4000,"compact":true,"fields":["year"],"timed":true}"#,
            r#"{"pointers":["docs/a.md"],"size":100,"outline":false,"find":null,"fields":["year"]}"#,
            r#"{"collections":["docs"]}"#,
        ]
    );
    Ok(())
}

#[test]
fn a_sync_says_when_it_wants_its_answer_beside_the_call_and_every_other_call_says_nothing() -> Tested {
    let server =
        Fixed::start(vec![route("/v1/sync", 200, r#"{"synced": []}"#), route("/v1/search", 200, r#"{"hits": []}"#)])?;
    let answers = [Some(AnswerTime::OnceDone), Some(AnswerTime::Within(PATIENCE)), None];
    for call in answers.map(syncing).into_iter().chain([searching()]) {
        far().call(&remote(&server.address, "tok"), &call, CallWait::Within(PATIENCE), &Asker::default())?;
    }
    let said: Vec<Option<String>> = server.seen().into_iter().map(|one| one.answer).collect();
    assert_eq!(said, [Some("done".to_owned()), Some("5".to_owned()), None, None]);
    Ok(())
}

fn blamed(address: &str, call: &Call, patience: Duration) -> Result<Fault, String> {
    far()
        .call(&remote(address, "tok"), call, CallWait::Within(patience), &Asker::default())
        .err()
        .ok_or_else(|| format!("{address} answered"))
}

const fn kind(fault: &Fault) -> &'static str {
    match fault {
        Fault::Misasked(_) => "misasked",
        Fault::Refused(_) => "refused",
        Fault::Failed(_) => "failed",
        Fault::Unreachable(_) => "unreachable",
    }
}

#[test]
fn a_remote_nobody_listens_at_is_unreachable_and_one_that_stays_silent_is_given_up_on() -> Tested {
    let address = "127.0.0.1:1";
    let nobody = blamed(address, &searching(), BRIEF)?;
    assert_eq!(kind(&nobody), "unreachable");
    assert!(nobody.to_string().starts_with(&format!("{address} could not be reached: ")), "{nobody}");
    let silent = Canned::start(Vec::new(), Duration::from_secs(30))?;
    let gave_up = blamed(&silent.address, &Call::Status, BRIEF)?;
    assert_eq!(kind(&gave_up), "failed");
    assert!(gave_up.to_string().starts_with(&format!("{} did not answer within 200 ms", silent.address)), "{gave_up}");
    let nowhere = blamed("not an address", &Call::Status, PATIENCE)?;
    assert_eq!(kind(&nowhere), "unreachable");
    Ok(())
}

#[test]
fn an_answer_that_goes_on_past_what_is_read_is_given_up() -> Tested {
    let server = Acceptor::start(|mut stream: TcpStream| {
        stream.read(&mut [0_u8; 4096]).unwrap_or_default();
        stream.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4000001\r\n").unwrap_or_default();
        let piece = vec![b' '; 1 << 20];
        while stream.write_all(&piece).is_ok() {}
    })?;
    let endless = blamed(&server.address, &Call::Status, PATIENCE)?;
    let said = format!("{} answered past what is read: length limit exceeded", server.address);
    assert_eq!(endless, Fault::Failed(said));
    Ok(())
}

#[test]
fn an_answer_that_breaks_off_or_is_no_http_is_reported_with_where_it_came_from() -> Tested {
    let cut = Canned::start(b"HTTP/1.1 200 X\r\nContent-Length: 100\r\n\r\nshort".to_vec(), Duration::ZERO)?;
    let short = blamed(&cut.address, &Call::Status, PATIENCE)?;
    assert_eq!(kind(&short), "unreachable");
    assert!(short.to_string().starts_with(&format!("{} broke off the call: ", cut.address)), "{short}");
    let odd = Canned::start(b"HTTP/1.1 abc X\r\nContent-Length: 0\r\n\r\n".to_vec(), Duration::ZERO)?;
    let strange = blamed(&odd.address, &Call::Status, PATIENCE)?;
    assert_eq!(kind(&strange), "failed");
    assert!(strange.to_string().starts_with(&format!("{} broke off the call: ", odd.address)), "{strange}");
    let ended = Canned::start(Vec::new(), Duration::ZERO)?;
    let hung_up = blamed(&ended.address, &Call::Status, PATIENCE)?;
    assert_eq!(kind(&hung_up), "unreachable");
    assert!(hung_up.to_string().starts_with(&format!("{} broke off the call: ", ended.address)), "{hung_up}");
    Ok(())
}

#[test]
fn an_answer_that_promises_more_than_64_mib_is_refused_before_it_is_read() -> Tested {
    let past = (64_u64 << 20) + 1;
    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {past}\r\n\r\n");
    let big = Canned::start(head.into_bytes(), Duration::from_secs(30))?;
    let promised = blamed(&big.address, &Call::Status, PATIENCE)?;
    assert_eq!(promised, Fault::Failed(format!("{} promised more than 64 MiB: none of it is read", big.address)));
    Ok(())
}

#[test]
fn an_answer_that_promises_exactly_64_mib_is_read_rather_than_refused() -> Tested {
    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", 64_u64 << 20);
    let silent = Canned::start(head.into_bytes(), Duration::from_secs(30))?;
    let waited = blamed(&silent.address, &Call::Status, Duration::from_millis(200))?;
    assert_eq!(kind(&waited), "failed");
    assert!(waited.to_string().starts_with(&format!("{} did not answer within 200 ms", silent.address)), "{waited}");
    Ok(())
}

#[test]
fn a_home_with_a_network_door_answers_another_through_the_far() -> Tested {
    let hosted = Hosted::doored()?;
    let listen = hosted.network()?;
    let remote = Given { name: "remote", collections: &["alpha"], rights: Rights::default(), secret: "net-secret" };
    granted(&hosted.rig.home, &remote)?;
    let door =
        Remote { address: listen, token: Secret::new("net-secret"), collection: "alpha".to_owned(), certificate: None };
    let Reply::Collections(found) =
        far().call(&door, &Call::Collections, CallWait::Within(PATIENCE), &Asker::default())?
    else {
        return Err("no collections".into());
    };
    assert_eq!(found.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["alpha"]);
    let wrong = Remote { token: Secret::new("wrong"), ..door };
    let refused = far().call(&wrong, &Call::Collections, CallWait::Within(PATIENCE), &Asker::default());
    assert_eq!(
        refused,
        Err(Fault::Refused("the token is missing or wrong: send Authorization: Bearer TOKEN".to_owned()))
    );
    drop(hosted);
    Ok(())
}

#[test]
fn a_sync_of_a_home_fails_not_over_a_collection_whose_token_may_only_search_unless_it_names_it() -> Tested {
    let hosted = Hosted::doored()?;
    let given = Given { name: "remote", collections: &["alpha"], rights: Rights::default(), secret: "net-secret" };
    granted(&hosted.rig.home, &given)?;
    let door = Remote { collection: "alpha".to_owned(), ..remote(&hosted.network()?, "net-secret") };
    let near = Rig::new()?;
    let mounted = Config { collections: [("team".to_owned(), Origin::Remote(door))].into(), ..Config::default() };
    near.home.write(&mounted)?;
    let engine = near.engine_with(Arc::new(far()))?;
    let told = |collections: &[&str]| -> Result<_, Fault> {
        let collections = collections.iter().map(|name| (*name).to_owned()).collect();
        let reply = engine.call(&Call::Sync(Syncing { collections, answer: Some(AnswerTime::OnceDone) }))?;
        let Reply::Synced(told) = reply else { return Err(Fault::Failed("no report".to_owned())) };
        Ok(told.into_iter().map(|one| (one.name.clone(), one.faulted(), one.fault)).collect::<Vec<_>>())
    };
    let refusal = "this token may search and read its collections but may not sync".to_owned();
    assert_eq!(told(&[])?, [("team".to_owned(), false, None)]);
    assert_eq!(told(&["team"])?, [("team".to_owned(), true, Some(refusal))]);
    Ok(())
}

#[test]
fn a_token_that_cannot_be_a_header_is_reported_as_a_call_that_cannot_be_written() -> Tested {
    let server = Fixed::start(vec![route("/v1/status", 200, "{}")])?;
    let unsent = far().call(
        &remote(&server.address, "two\nlines"),
        &Call::Status,
        CallWait::Within(PATIENCE),
        &Asker::default(),
    );
    let Err(Fault::Failed(said)) = unsent else { return Err("a token with a newline was sent".into()) };
    assert!(said.starts_with(&format!("the call to {} cannot be written: ", server.address)), "{said}");
    Ok(())
}

#[test]
fn a_hit_of_an_engine_that_does_not_say_where_it_matches_still_reads_and_one_without_it_is_silent() -> Tested {
    let older = r#"{"hits":[{"at":"docs/a.md:1-2","text":"wireguard"}]}"#;
    let Ok(Reply::Answer(read)) = through(path_of(&searching()), 200, older, &searching())? else {
        return Err("no answer".into());
    };
    assert_eq!(read.hits.iter().map(|hit| hit.focus).collect::<Vec<_>>(), [None]);
    assert!(!shown(&Reply::Answer(read)).contains("match"));
    Ok(())
}
