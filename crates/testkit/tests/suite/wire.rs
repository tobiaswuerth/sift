use std::time::Duration;

use sift_testkit::wire::{Canned, exchange};

type Tested = Result<(), Box<dyn std::error::Error>>;

const CALL: &[u8] = b"POST /v1/status HTTP/1.1\r\nContent-Length: 0\r\n\r\n";

fn failure_of(reply: &[u8]) -> Result<String, Box<dyn std::error::Error>> {
    let canned = Canned::start(reply.to_vec(), Duration::ZERO)?;
    let found = exchange(&canned.address, CALL);
    Ok(found.err().ok_or("an error")?.to_string())
}

#[test]
fn an_answer_with_no_head_or_no_status_is_an_error_saying_so() -> Tested {
    assert_eq!(failure_of(b"no head at all")?, "no head came back");
    assert_eq!(failure_of(b"HTTP/1.1 abc X\r\n\r\n")?, "no status in `HTTP/1.1 abc X`");
    Ok(())
}

#[test]
fn a_canned_answer_comes_back_as_it_was_given() -> Tested {
    let canned = Canned::start(b"HTTP/1.1 200 X\r\nContent-Length: 2\r\n\r\nok".to_vec(), Duration::ZERO)?;
    let answer = exchange(&canned.address, CALL)?;
    assert_eq!((answer.status, answer.text().as_str()), (200, "ok"));
    Ok(())
}
