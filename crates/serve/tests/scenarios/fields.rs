use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use sift_serve::call::Call;
use sift_serve::client::Caller;
use sift_serve::door::DOOR;

use crate::common::{Tested, options};
use crate::shelf::home_in;

/// A server that reads one request and writes the given bytes in pieces, then closes.
fn serving(pieces: Vec<Vec<u8>>) -> Result<(String, JoinHandle<()>), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let worker = thread::spawn(move || {
        let Ok((stream, _)) = listener.accept() else { return };
        let mut reader = BufReader::new(&stream);
        let mut length = 0_usize;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                break;
            }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap_or(0);
            }
        }
        let mut body = vec![0_u8; length];
        reader.read_exact(&mut body).ok();
        let mut out = &stream;
        for piece in pieces {
            if out.write_all(&piece).and_then(|()| out.flush()).is_err() {
                return;
            }
        }
    });
    Ok((address, worker))
}

fn status_through(pieces: Vec<Vec<u8>>) -> Result<Result<Vec<u8>, String>, Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let home = home_in(&dir.path().join("home"));
    let (address, worker) = serving(pieces)?;
    home.put(DOOR, format!("{{\"address\":\"{address}\",\"token\":\"t\"}}").as_bytes())?;
    let caller = Arc::new(Caller::new(home, options()));
    let answer = caller.call(&Call::Status);
    drop(caller);
    worker.join().ok();
    Ok(answer)
}

fn head(length: u64) -> Vec<u8> {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
    )
    .into_bytes()
}

#[test]
fn an_answer_that_arrives_in_pieces_is_read_whole() -> Tested {
    let body = br#"{"home":"far away","door":"x"}"#;
    let (first, rest) = body.split_at(7);
    let answer = status_through(vec![head(u64::try_from(body.len())?), first.to_vec(), rest.to_vec()])?;
    assert_eq!(answer, Ok(body.to_vec()));
    Ok(())
}

#[test]
fn an_answer_cut_short_is_reported_as_broken_off() -> Tested {
    let answer = status_through(vec![head(1000), b"{\"home\":".to_vec()])?;
    let said = answer.err().unwrap_or_default();
    assert!(said.ends_with("broke off its answer"), "{said}");
    Ok(())
}

#[test]
fn an_answer_that_promises_more_than_64_mib_is_refused_before_it_is_read() -> Tested {
    let past = 64_u64 << 20;
    let answer = status_through(vec![head(past + 1)])?;
    let said = answer.err().unwrap_or_default();
    assert!(said.contains("answered oddly"), "{said}");
    let at_most = status_through(vec![head(past), b"{}".to_vec()])?;
    let said = at_most.err().unwrap_or_default();
    assert!(said.ends_with("broke off its answer"), "64 MiB itself is allowed: {said}");
    Ok(())
}

#[test]
fn an_answer_without_a_body_that_promises_none_is_empty() -> Tested {
    let answer = status_through(vec![head(0)])?;
    assert_eq!(answer, Ok(Vec::new()));
    Ok(())
}
