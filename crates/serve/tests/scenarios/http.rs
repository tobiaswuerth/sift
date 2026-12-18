use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use sift_serve::door::DOOR;
use sift_serve::host::Host;
use sift_store::failure::Failure;
use sift_testkit::wire::{exchange, free_address, request};

use crate::common::{Hosted, Site, Tested, at, door_of, folders, json, opened};

fn head(first: &str, token: &str, fields: &str) -> String {
    format!("{first}\r\nHost: x\r\nAuthorization: Bearer {token}\r\n{fields}\r\n")
}

fn status_of(hosted: &Hosted, raw: &str) -> Result<(u16, String), Box<dyn std::error::Error>> {
    let answer = exchange(&hosted.address, raw.as_bytes())?;
    Ok((answer.status, at(&json(&answer.body)?, "/error")))
}

#[test]
fn a_missing_or_wrong_token_is_answered_401_before_anything_else_is_looked_at() -> Tested {
    let hosted = Hosted::new()?;
    let almost = hosted.token.get(..hosted.token.len() - 1).unwrap_or_default().to_owned();
    for token in [None, Some(""), Some("wrong"), Some(almost.as_str()), Some(&format!("{}0", hosted.token))] {
        for path in ["/v1/status", "/elsewhere", "/v1/nope"] {
            let answer = request(&hosted.address, path, token, "{}")?;
            assert_eq!(answer.status, 401, "{token:?} {path}");
            assert!(at(&json(&answer.body)?, "/error").contains("Authorization: Bearer TOKEN"));
        }
    }
    let bare = format!("POST /v1/status HTTP/1.1\r\nAuthorization: {}\r\nContent-Length: 2\r\n\r\n{{}}", hosted.token);
    assert_eq!(exchange(&hosted.address, bare.as_bytes())?.status, 401, "the scheme Bearer is required");
    Ok(())
}

#[test]
fn a_path_outside_v1_is_404_naming_the_calls() -> Tested {
    let hosted = Hosted::new()?;
    for path in ["/", "/v1", "/status", "/v2/status", "/V1/status", "v1/status"] {
        let answer = hosted.post(path, "{}")?;
        assert_eq!(answer.status, 404, "{path}");
        assert!(at(&json(&answer.body)?, "/error").contains("search, read, collections, sync, status"));
    }
    Ok(())
}

#[test]
fn only_post_is_allowed_whatever_the_token() -> Tested {
    let hosted = Hosted::new()?;
    for method in ["GET", "PUT", "DELETE", "HEAD", "post", "OPTIONS"] {
        for token in [hosted.token.as_str(), "wrong"] {
            let raw = head(&format!("{method} /v1/status HTTP/1.1"), token, "Content-Length: 0\r\n");
            assert_eq!(status_of(&hosted, &raw)?.0, 405, "{method}");
        }
    }
    Ok(())
}

#[test]
fn a_request_that_breaks_the_subset_is_answered_400_with_the_reason() -> Tested {
    let hosted = Hosted::new()?;
    let token = hosted.token.as_str();
    let line = "POST /v1/status HTTP/1.1";
    let cases = [
        ("POST /v1/status\r\n\r\n".to_owned(), "the request line is not"),
        ("POST /v1/status HTTP/2\r\n\r\n".to_owned(), "the request line is not"),
        ("POST /v1/status HTTP/1.1 extra\r\n\r\n".to_owned(), "the request line is not"),
        (format!("{line}\nContent-Length: 0\n\n"), "CRLF"),
        (format!("{line}\r\nContent-Length: 0\r\n"), "ended early"),
        (String::new(), "ended early"),
        ("\r\n".to_owned(), "the head is empty"),
        (head(line, token, "NoColon\r\n"), "holds no colon"),
        (head(line, token, "Content-Length: many\r\n"), "not a number"),
        (head(line, token, "Content-Length: -1\r\n"), "not a number"),
        (head(line, token, "Content-Length: 1\r\nContent-Length: 1\r\n\r\nx"), "give one Content-Length"),
        (head(line, token, "Content-Length: 1048577\r\n"), "give one Content-Length of at most 1048576"),
        (head(line, token, "Content-Length: 99999999999999999999\r\n"), "not a number"),
        (head(line, token, "Transfer-Encoding: chunked\r\n"), "Transfer-Encoding is not accepted"),
        (head(line, token, "Content-Length: 100\r\n\r\nshort"), "shorter than its Content-Length"),
    ];
    for (raw, reason) in cases {
        let (status, said) = status_of(&hosted, &raw)?;
        assert_eq!(status, 400, "{raw:?}");
        assert!(said.contains(reason), "{raw:?} gave `{said}`, which lacks `{reason}`");
    }
    Ok(())
}

#[test]
fn a_head_that_is_not_utf8_is_refused() -> Tested {
    let hosted = Hosted::new()?;
    let mut raw = head("POST /v1/status HTTP/1.1", &hosted.token, "X-Bad: ").into_bytes();
    raw.truncate(raw.len() - 2);
    raw.extend_from_slice(&[0xff, 0xfe, b'\r', b'\n', b'\r', b'\n']);
    let answer = exchange(&hosted.address, &raw)?;
    assert_eq!(answer.status, 400);
    assert!(answer.text().contains("not UTF-8"));
    Ok(())
}

#[test]
fn a_head_that_fills_sixteen_kib_without_ending_is_refused_as_too_long() -> Tested {
    let hosted = Hosted::new()?;
    let start = "POST /v1/status HTTP/1.1\r\nX-Long: ";
    let raw = format!("{start}{}", "a".repeat((16 << 10) - start.len()));
    let (status, said) = status_of(&hosted, &raw)?;
    assert_eq!(status, 400);
    assert!(said.contains("too long"), "{said}");
    Ok(())
}

#[test]
fn a_head_far_over_sixteen_kib_is_answered_400_instead_of_resetting_the_caller() -> Tested {
    let hosted = Hosted::new()?;
    let raw = format!("POST /v1/status HTTP/1.1\r\nX-Long: {}\r\n\r\n", "a".repeat(512 << 10));
    let (status, said) = status_of(&hosted, &raw)?;
    assert_eq!(status, 400);
    assert!(said.contains("too long"), "{said}");
    Ok(())
}

#[test]
fn http_one_point_zero_header_case_and_spacing_are_accepted() -> Tested {
    let hosted = Hosted::new()?;
    let raw =
        format!("POST /v1/status HTTP/1.0\r\nAUTHORIZATION:   Bearer {}  \r\ncontent-length:0\r\n\r\n", hosted.token);
    let answer = exchange(&hosted.address, raw.as_bytes())?;
    assert_eq!(answer.status, 200, "{}", answer.text());
    Ok(())
}

#[test]
fn a_body_of_exactly_one_mib_is_read_and_one_byte_more_is_refused() -> Tested {
    let hosted = Hosted::new()?;
    let query = "{\"query\": \"wireguard\"}";
    let body = format!("{query}{}", " ".repeat((1 << 20) - query.len()));
    assert_eq!(body.len(), 1 << 20);
    assert_eq!(hosted.post("/v1/search", &body)?.status, 200);
    let raw = head("POST /v1/search HTTP/1.1", &hosted.token, "Content-Length: 1048577\r\n");
    assert_eq!(exchange(&hosted.address, raw.as_bytes())?.status, 400);
    Ok(())
}

#[test]
fn a_good_call_is_answered_200_with_a_json_body_and_a_closed_connection() -> Tested {
    let hosted = Hosted::new()?;
    let answer = hosted.post("/v1/collections", "")?;
    assert_eq!(answer.status, 200);
    let value = json(&answer.body)?;
    assert_eq!(at(&value, "/collections/0/name"), "alpha");
    assert_eq!(at(&value, "/collections/1/name"), "beta");
    let found = json(&hosted.post("/v1/search", "{\"query\": \"wireguard\"}")?.body)?;
    assert!(at(&found, "/hits/0/at").contains('/'), "{found}");
    Ok(())
}

#[test]
fn a_call_the_engine_refuses_is_answered_400_with_its_message() -> Tested {
    let hosted = Hosted::new()?;
    let answer = hosted.post("/v1/search", "{\"query\": \"x\", \"collections\": [\"zeta\"]}")?;
    assert_eq!(answer.status, 400);
    assert!(at(&json(&answer.body)?, "/error").contains("the collections are alpha, beta"));
    Ok(())
}

#[test]
fn an_unknown_call_is_400_naming_the_calls() -> Tested {
    let hosted = Hosted::new()?;
    for path in ["/v1/nope", "/v1/", "/v1/search/more", "/v1/Search"] {
        let answer = hosted.post(path, "{}")?;
        assert_eq!(answer.status, 400, "{path}");
        let said = at(&json(&answer.body)?, "/error");
        assert!(said.contains("the calls are search, read, collections, sync, status and stop"), "{said}");
    }
    Ok(())
}

#[test]
fn the_door_file_is_there_while_the_host_lives_and_gone_after_it() -> Tested {
    let hosted = Hosted::new()?;
    let (address, token) = door_of(&hosted.home)?;
    assert!(address.starts_with("127.0.0.1:"), "{address}");
    assert_eq!(token.len(), 48);
    assert!(token.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let state = json(&hosted.post("/v1/status", "{}")?.body)?;
    assert_eq!(at(&state, "/door"), address);
    let (home, host) = (hosted.home.clone(), hosted.host);
    drop(host);
    assert_eq!(home.get(DOOR)?, None);
    Ok(())
}

#[test]
fn a_closed_host_stops_answering_and_the_home_can_be_opened_again() -> Tested {
    let hosted = Hosted::new()?;
    let (home, address) = (hosted.home.clone(), hosted.address.clone());
    drop(hosted.host);
    drop(hosted.engine);
    sift_testkit::clock::until(|| opened(&home).is_ok());
    sift_testkit::clock::until(|| TcpStream::connect(&address).is_err());
    Ok(())
}

#[test]
fn a_door_file_that_names_another_door_survives_the_host() -> Tested {
    let hosted = Hosted::new()?;
    hosted.home.put(DOOR, b"{\"address\":\"127.0.0.1:1\",\"token\":\"theirs\"}")?;
    let home = hosted.home.clone();
    drop(hosted.host);
    assert_eq!(home.get(DOOR)?, Some(b"{\"address\":\"127.0.0.1:1\",\"token\":\"theirs\"}".to_vec()));
    Ok(())
}

#[test]
fn each_host_draws_its_own_token() -> Tested {
    let first = Hosted::new()?;
    let second = Hosted::new()?;
    assert_ne!(first.token, second.token);
    Ok(())
}

#[test]
fn a_network_door_answers_with_its_own_token_and_the_local_door_with_its_own() -> Tested {
    let listen = free_address()?;
    let wanted = listen.clone();
    let hosted = Hosted::over(|config| {
        config.listen = Some(wanted);
        config.token = Some("net-secret".to_owned());
    })?;
    assert_eq!(hosted.host.network().map(|place| place.to_string()), Some(listen.clone()));
    assert_eq!(request(&listen, "/v1/status", Some("net-secret"), "{}")?.status, 200);
    assert_eq!(request(&listen, "/v1/status", Some(&hosted.token), "{}")?.status, 401);
    assert_eq!(request(&listen, "/v1/status", None, "{}")?.status, 401);
    assert_eq!(request(&hosted.address, "/v1/status", Some("net-secret"), "{}")?.status, 401);
    assert_eq!(hosted.post("/v1/status", "{}")?.status, 200);
    let (address, _) = door_of(&hosted.home)?;
    assert_eq!(address, hosted.address, "the door file names the local door, never the network one");
    Ok(())
}

#[test]
fn a_network_door_without_a_token_refuses_to_open() -> Tested {
    let site = Site::new()?;
    let (alpha, _) = site.notes()?;
    let home = site.home("home");
    let mut config = folders(&[("alpha", &alpha)]);
    config.listen = Some("127.0.0.1:0".to_owned());
    home.write(&config)?;
    let engine = opened(&home)?;
    let refused = Host::open(&engine).err().unwrap_or_default();
    assert!(refused.contains("the network door needs a token"), "{refused}");
    assert_eq!(home.get(DOOR)?, None, "no door file for a host that did not open");
    Ok(())
}

#[test]
fn a_network_door_on_an_address_in_use_refuses_to_open() -> Tested {
    let taken = std::net::TcpListener::bind("127.0.0.1:0")?;
    let address = taken.local_addr()?.to_string();
    let hosted = Hosted::over(|config| {
        config.listen = Some("127.0.0.1:0".to_owned());
        config.token = Some("t".to_owned());
    })?;
    let mut config = hosted.engine.config()?;
    config.listen = Some(address.clone());
    drop(hosted.host);
    hosted.home.write(&config)?;
    let refused = Host::open(&hosted.engine).err().unwrap_or_default();
    assert!(refused.contains(&address) && refused.contains("cannot be opened"), "{refused}");
    Ok(())
}

#[test]
fn sixty_four_calls_at_once_are_served_and_the_next_is_told_to_try_again() -> Tested {
    let hosted = Hosted::new()?;
    let idle: Vec<TcpStream> = (0..64).map(|_| TcpStream::connect(&hosted.address)).collect::<Result<_, _>>()?;
    let busy = exchange(&hosted.address, b"")?;
    assert_eq!(busy.status, 503);
    assert!(at(&json(&busy.body)?, "/error").contains("try again"));
    let body = "x".repeat(300_000);
    let refused = request(&hosted.address, "/v1/search", Some(&hosted.token), &body)?;
    assert_eq!(refused.status, 503, "a caller that sends a body still reads the answer");
    drop(idle);
    sift_testkit::clock::until(|| hosted.post("/v1/status", "{}").is_ok_and(|answer| answer.status == 200));
    Ok(())
}

#[test]
fn an_engine_that_is_owned_elsewhere_cannot_be_opened_behind_a_second_host() -> Tested {
    let hosted = Hosted::new()?;
    assert!(matches!(opened(&hosted.home).err(), Some(Failure::Owned(_))));
    Ok(())
}

#[test]
fn a_stop_through_the_door_of_an_engine_not_served_is_refused() -> Tested {
    let hosted = Hosted::new()?;
    let answer = hosted.post("/v1/stop", "{}")?;
    assert_eq!(answer.status, 400);
    assert!(at(&json(&answer.body)?, "/error").contains("there is no `sift serve` to stop"));
    hosted.engine.halt.serve();
    let stopping = hosted.post("/v1/stop", "")?;
    assert_eq!((stopping.status, json(&stopping.body)?), (200, serde_json::json!({ "stopping": true })));
    Ok(())
}

/// Sends a head line by line, one byte at a time with a pause, until the door answers or closes; the time it took.
fn trickled(address: &str, pause: Duration, most: Duration) -> Result<(Duration, String), Box<dyn std::error::Error>> {
    let mut stream = TcpStream::connect(address)?;
    stream.set_read_timeout(Some(pause))?;
    let started = std::time::Instant::now();
    let mut answer = Vec::new();
    for byte in b"POST /v1/status HTTP/1.1\r\nX-Slow: ".iter().cycle() {
        if started.elapsed() > most || stream.write_all(&[*byte]).is_err() {
            break;
        }
        let mut piece = [0; 256];
        match stream.read(&mut piece) {
            Ok(0) => break,
            Ok(count) => answer.extend(piece.get(..count).unwrap_or_default()),
            Err(_) => {}
        }
        if !answer.is_empty() {
            break;
        }
    }
    Ok((started.elapsed(), String::from_utf8_lossy(&answer).into_owned()))
}

#[test]
fn a_caller_that_trickles_its_request_is_cut_off_within_five_seconds() -> Tested {
    let hosted = Hosted::new()?;
    let (took, answer) = trickled(&hosted.address, Duration::from_millis(300), Duration::from_secs(12))?;
    assert!(took >= Duration::from_secs(4) && took < Duration::from_secs(8), "{took:?}");
    assert!(answer.is_empty() || answer.starts_with("HTTP/1.1 400"), "{answer}");
    Ok(())
}

#[test]
fn with_every_place_held_by_slow_callers_another_is_turned_away_at_once_and_served_after() -> Tested {
    let hosted = Hosted::new()?;
    let mut held = Vec::new();
    for _ in 0..64 {
        let mut stream = TcpStream::connect(&hosted.address)?;
        stream.write_all(b"POST /v1/status HTTP/1.1\r\n")?;
        held.push(stream);
    }
    let (took, answer) = trickled(&hosted.address, Duration::from_millis(50), Duration::from_secs(4))?;
    assert!(answer.starts_with("HTTP/1.1 503") && took < Duration::from_secs(2), "{took:?} {answer}");
    let started = std::time::Instant::now();
    sift_testkit::clock::until(|| {
        hosted.post("/v1/status", "{}").is_ok_and(|answer| answer.status == 200)
            || started.elapsed() > Duration::from_secs(9)
    });
    assert_eq!(hosted.post("/v1/status", "{}")?.status, 200);
    drop(held);
    Ok(())
}
