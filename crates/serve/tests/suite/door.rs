use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

use sift_engine::call::Call;
use sift_engine::config::{Origin, Remote, Secret};
use sift_engine::door::DOOR;
use sift_engine::far::Far;
use sift_engine::fault::Fault;
use sift_engine::reply::Reply;
use sift_testkit::clock::until;
use sift_testkit::wire::{exchange, request};

use crate::raw::{answer, drained, head, sent};
use crate::rig::{Hosted, Tested, at, door_of, json};

const MISSING_TOKEN: &str = "the token is missing or wrong: send Authorization: Bearer TOKEN";
const CALLS_UNDER_V1: &str = "the calls live under /v1/: search, read, collections, sync, load, status, stop";
const ONLY_POST: &str = "every call is a POST of JSON";
const MOST_BODY: usize = 1 << 20;
const MOST_OPEN: usize = 64;
const PATIENCE: Duration = Duration::from_secs(5);

fn error_of(raw: &[u8]) -> Result<(u16, String), Box<dyn std::error::Error>> {
    let response = answer(raw);
    Ok((response.status, at(&json(&response.body)?, "/error")))
}

#[test]
fn a_missing_or_wrong_token_is_answered_401_before_the_path_is_looked_at() -> Tested {
    let hosted = Hosted::new()?;
    let almost = hosted.token.get(..hosted.token.len() - 1).unwrap_or_default().to_owned();
    let longer = format!("{}0", hosted.token);
    for token in [None, Some(""), Some("wrong"), Some(almost.as_str()), Some(longer.as_str())] {
        for path in ["/v1/status", "/elsewhere", "/v1/nope"] {
            let answered = request(&hosted.address, path, token, "{}")?;
            assert_eq!(answered.status, 401, "{token:?} {path}");
            assert_eq!(at(&json(&answered.body)?, "/error"), MISSING_TOKEN, "{token:?} {path}");
        }
    }
    let bare = format!("POST /v1/status HTTP/1.1\r\nAuthorization: {}\r\nContent-Length: 2\r\n\r\n{{}}", hosted.token);
    assert_eq!(exchange(&hosted.address, bare.as_bytes())?.status, 401);
    Ok(())
}

#[test]
fn a_same_length_token_that_differs_in_one_or_two_places_is_refused() -> Tested {
    let hosted = Hosted::new()?;
    let token = hosted.token.as_bytes();
    let first = *token.first().ok_or("the token is empty")?;
    let mut replaced = token.to_vec();
    let Some(held) = replaced.first_mut() else { return Err("the token is empty".into()) };
    *held = if first == b'0' { b'1' } else { b'0' };
    let mut swapped = token.to_vec();
    let other = token.iter().position(|value| *value != first).ok_or("the token has one byte")?;
    swapped.swap(0, other);
    for wrong in [replaced, swapped] {
        let wrong = String::from_utf8(wrong)?;
        assert_ne!(wrong, hosted.token);
        let answered = request(&hosted.address, "/v1/status", Some(&wrong), "{}")?;
        assert_eq!(answered.status, 401, "{wrong}");
        assert_eq!(at(&json(&answered.body)?, "/error"), MISSING_TOKEN);
    }
    Ok(())
}

#[test]
fn a_path_outside_v1_is_404_naming_the_calls() -> Tested {
    let hosted = Hosted::new()?;
    for path in ["/", "/v1", "/status", "/v2/status", "/V1/status"] {
        let (status, said) = hosted.value(path, "{}").map(|(status, body)| (status, at(&body, "/error")))?;
        assert_eq!((status, said.as_str()), (404, CALLS_UNDER_V1), "{path}");
    }
    Ok(())
}

#[test]
fn only_post_is_allowed_whatever_the_token() -> Tested {
    let hosted = Hosted::new()?;
    for method in ["GET", "PUT", "DELETE", "OPTIONS", "post"] {
        for token in [hosted.token.as_str(), "wrong"] {
            let raw = head(&format!("{method} /v1/status HTTP/1.1"), token, "Content-Length: 0\r\n");
            let refused = exchange(&hosted.address, raw.as_bytes())?;
            assert_eq!((refused.status, at(&json(&refused.body)?, "/error")), (405, ONLY_POST.to_owned()), "{method}");
        }
    }
    let raw = head("HEAD /v1/status HTTP/1.1", &hosted.token, "");
    assert_eq!(exchange(&hosted.address, raw.as_bytes())?.status, 405);
    Ok(())
}

#[test]
fn an_unknown_call_is_400_naming_the_calls() -> Tested {
    let hosted = Hosted::new()?;
    for path in ["/v1/nope", "/v1/", "/v1/search/more", "/v1/Search"] {
        let (status, body) = hosted.value(path, "{}")?;
        let said = at(&body, "/error");
        assert_eq!(status, 400, "{path}");
        assert!(said.ends_with("the calls are search, read, collections, sync, load, status and stop"), "{said}");
    }
    Ok(())
}

#[test]
fn a_good_call_is_answered_200_with_the_engines_answer() -> Tested {
    let hosted = Hosted::new()?;
    let (listed_status, listed) = hosted.value("/v1/collections", "")?;
    assert_eq!(
        (listed_status, at(&listed, "/collections/0/name"), at(&listed, "/collections/1/name")),
        (200, "alpha".into(), "beta".into())
    );
    let (status, found) = hosted.value("/v1/search", "{\"query\": \"wireguard\"}")?;
    let vpn =
        "# VPN access\n\nConnect with the wireguard client.\n\n## Windows\n\nInstall the wireguard tunnel service.";
    let wanted = serde_json::json!({ "hits": [
        { "at": "beta/keys/rotate.txt:1-1", "text": "The wireguard keys rotate every quarter." },
        { "at": "alpha/vpn.md:1-7", "under": "VPN access", "text": vpn },
    ] });
    assert_eq!((status, found), (200, wanted));
    Ok(())
}

#[test]
fn a_call_the_engine_refuses_is_answered_400_with_its_message() -> Tested {
    let hosted = Hosted::new()?;
    let (status, refused) = hosted.value("/v1/search", "{\"query\": \"x\", \"collections\": [\"zeta\"]}")?;
    assert_eq!(
        (status, at(&refused, "/error")),
        (400, "there is no collection `zeta`: the collections are alpha, beta".to_owned())
    );
    Ok(())
}

#[test]
fn a_call_the_home_cannot_serve_is_answered_500_with_the_reason() -> Tested {
    let hosted = Hosted::new()?;
    hosted.rig.home.put("sift.toml", b"{")?;
    let (status, said) = hosted.value("/v1/collections", "")?;
    assert_eq!(status, 500);
    assert!(at(&said, "/error").contains("sift.toml"), "{said}");
    Ok(())
}

#[test]
fn a_stop_is_answered_and_asked_of_the_engine() -> Tested {
    let hosted = Hosted::new()?;
    let (status, body) = hosted.value("/v1/stop", "")?;
    assert_eq!((status, body), (200, serde_json::json!({ "stopping": true })));
    assert!(hosted.engine.halt().asked(Duration::ZERO));
    Ok(())
}

#[test]
fn a_request_that_breaks_the_subset_is_answered_400() -> Tested {
    let hosted = Hosted::new()?;
    let token = hosted.token.as_str();
    let line = "POST /v1/status HTTP/1.1";
    let cases = [
        "POST /v1/status\r\n\r\n".to_owned(),
        "POST /v1/status HTTP/1.1 extra\r\n\r\n".to_owned(),
        head(line, token, "NoColon\r\n"),
        head(line, token, "Content-Length: many\r\n"),
        head(line, token, "Content-Length: -1\r\n"),
        head(line, token, "Content-Length: 1\r\nContent-Length: 2\r\n\r\nx"),
        head(line, token, "Content-Length: 99999999999999999999\r\n"),
    ];
    for raw in cases {
        assert_eq!(exchange(&hosted.address, raw.as_bytes())?.status, 400, "{raw:?}");
    }
    Ok(())
}

#[test]
fn a_head_over_sixteen_kib_is_refused() -> Tested {
    let hosted = Hosted::new()?;
    let raw = format!("POST /v1/status HTTP/1.1\r\nX-Long: {}\r\n\r\n", "a".repeat(20 << 10));
    let stream = sent(&hosted.address, raw.as_bytes())?;
    let got = drained(&stream)?;
    assert_eq!(answer(&got).status, 431);
    Ok(())
}

#[test]
fn http_one_point_zero_with_odd_header_case_and_spacing_is_accepted() -> Tested {
    let hosted = Hosted::new()?;
    let raw =
        format!("POST /v1/status HTTP/1.0\r\nAUTHORIZATION:   Bearer {}  \r\ncontent-length:0\r\n\r\n", hosted.token);
    assert_eq!(exchange(&hosted.address, raw.as_bytes())?.status, 200);
    Ok(())
}

#[test]
fn a_body_of_one_mib_is_read_and_one_byte_more_is_refused() -> Tested {
    let hosted = Hosted::new()?;
    let query = "{\"query\": \"wireguard\"}";
    let body = format!("{query}{}", " ".repeat(MOST_BODY - query.len()));
    assert_eq!(hosted.post("/v1/search", &body)?.status, 200);
    let announced = head("POST /v1/search HTTP/1.1", &hosted.token, &format!("Content-Length: {}\r\n", MOST_BODY + 1));
    let refused = exchange(&hosted.address, announced.as_bytes())?;
    assert_eq!(refused.status, 400);
    assert!(refused.text().contains("the body could not be read (give at most 1 MiB)"), "{}", refused.text());
    let chunked = head("POST /v1/search HTTP/1.1", &hosted.token, "Transfer-Encoding: chunked\r\n");
    let streamed = format!("{chunked}{MOST_BODY:x}\r\n{}\r\n1\r\nx\r\n0\r\n\r\n", " ".repeat(MOST_BODY));
    let overrun = answer(&drained(&sent(&hosted.address, streamed.as_bytes())?)?);
    assert_eq!(
        (overrun.status, at(&json(&overrun.body)?, "/error")),
        (400, "the body could not be read (give at most 1 MiB): length limit exceeded".to_owned())
    );
    Ok(())
}

#[test]
fn the_door_file_is_there_while_the_host_lives_and_gone_after_it() -> Tested {
    let hosted = Hosted::new()?;
    let (address, token) = door_of(&hosted.rig.home)?;
    assert!(address.starts_with("127.0.0.1:"), "{address}");
    assert_eq!(token.len(), 48);
    assert!(token.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(at(&hosted.value("/v1/status", "{}")?.1, "/door"), address);
    let (home, host) = (hosted.rig.home.clone(), hosted.host);
    drop(host);
    assert_eq!(home.get(DOOR)?, None);
    Ok(())
}

#[test]
fn a_door_file_that_names_another_door_survives_the_host() -> Tested {
    let hosted = Hosted::new()?;
    let theirs = b"{\"address\":\"127.0.0.1:1\",\"token\":\"theirs\"}";
    hosted.rig.home.put(DOOR, theirs)?;
    let home = hosted.rig.home.clone();
    drop(hosted.host);
    assert_eq!(home.get(DOOR)?, Some(theirs.to_vec()));
    Ok(())
}

#[test]
fn each_host_draws_its_own_token() -> Tested {
    let (first, second) = (Hosted::new()?, Hosted::new()?);
    assert_ne!(first.token, second.token);
    Ok(())
}

#[test]
fn a_closed_host_stops_answering_and_the_home_can_be_opened_again() -> Tested {
    let hosted = Hosted::new()?;
    let (rig, address) = (hosted.rig, hosted.address.clone());
    drop(hosted.host);
    drop(hosted.engine);
    assert_eq!(rig.engine().map(|_| ()), Ok(()));
    let reached = TcpStream::connect(&address).map(|_| ()).map_err(|error| error.kind());
    assert_eq!(reached, Err(io::ErrorKind::ConnectionRefused));
    Ok(())
}

#[test]
fn sixty_four_connections_at_once_are_served_and_the_next_is_told_to_try_again() -> Tested {
    let hosted = Hosted::new()?;
    let idle: Vec<TcpStream> = (0..MOST_OPEN).map(|_| TcpStream::connect(&hosted.address)).collect::<Result<_, _>>()?;
    let probe = head("POST /v1/status HTTP/1.1", &hosted.token, "Content-Length: 0\r\n");
    let refused = exchange(&hosted.address, probe.as_bytes())?;
    assert_eq!(
        (refused.status, at(&json(&refused.body)?, "/error")),
        (503, "too many calls at once: try again".to_owned())
    );
    let ask = format!("{}Content-Length: 2\r\n\r\n{{}}", head("POST /v1/status HTTP/1.1", &hosted.token, ""));
    for mut stream in idle {
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.write_all(ask.as_bytes())?;
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw)?;
        assert_eq!(answer(&raw).status, 200);
    }
    until(|| hosted.post("/v1/status", "{}").is_ok_and(|answered| answered.status == 200));
    Ok(())
}

#[test]
fn a_caller_that_stalls_its_head_or_its_body_is_cut_off() -> Tested {
    let hosted = Hosted::new()?;
    let mut headless = TcpStream::connect(&hosted.address)?;
    headless.write_all(b"POST /v1/status HTTP/1.1\r\nX-Slow: ")?;
    let bodiless = sent(
        &hosted.address,
        head("POST /v1/status HTTP/1.1", &hosted.token, "Content-Length: 100\r\n\r\nshort").as_bytes(),
    )?;
    let (said, silent) = (drained(&bodiless)?, drained(&headless)?);
    let (status, reason) = error_of(&said)?;
    assert_eq!(status, 400);
    assert!(reason.starts_with("the body did not arrive in time"), "{reason}");
    assert_eq!(silent, Vec::<u8>::new());
    Ok(())
}

struct Panicking;

impl Far for Panicking {
    fn call(&self, _: &Remote, _: &Call, _: Duration) -> Result<Reply, Fault> {
        std::panic::resume_unwind(Box::new("the far fell over"))
    }
}

#[test]
fn a_call_that_panics_is_answered_500_and_the_door_goes_on() -> Tested {
    let hosted = Hosted::faring(Arc::new(Panicking), |config| {
        let remote = Remote {
            address: "127.0.0.1:1".to_owned(),
            token: Secret::new("t"),
            collection: "docs".to_owned(),
            certificate: None,
        };
        config.collections.insert("far".to_owned(), Origin::Remote(remote));
    })?;
    let (status, said) = hosted.value("/v1/read", "{\"pointers\": \"far/a.md\"}")?;
    let said = at(&said, "/error");
    assert_eq!(status, 500);
    assert!(said.starts_with("the call broke off: task ") && said.contains("the far fell over"), "{said}");
    assert_eq!(hosted.value("/v1/status", "{}")?.0, 200);
    Ok(())
}
