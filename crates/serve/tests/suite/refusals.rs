use std::io::{ErrorKind, Read as _, Write as _};
use std::sync::Arc;
use std::time::Duration;

use sift_serve::host::DoorWaits;

use crate::door::error_of;
use crate::raw::{drained, head, sent};
use crate::rig::{BRIEF, Hosted, Rig, Tested, far};

const LARGE: usize = 3 << 20;
const LOOK: Duration = Duration::from_millis(100);
const TOO_LARGE: &str = "the body could not be read (give at most 1 MiB)";
const MISSING: &str = "the token is missing or wrong: send Authorization: Bearer TOKEN";

struct Unwelcome<'a> {
    token: &'a str,
    framing: String,
    begun: Vec<u8>,
    rest: Vec<u8>,
}

#[test]
fn a_refusal_is_sent_once_the_body_was_read_to_its_end_so_that_no_reset_takes_it_from_its_caller() -> Tested {
    let hosted = Hosted::new()?;
    let promised = |token, length| Unwelcome {
        token,
        framing: format!("Content-Length: {length}\r\n"),
        begun: vec![b'a'; length / 2],
        rest: vec![b'a'; length - length / 2],
    };
    let piece = [format!("{LARGE:x}\r\n").into_bytes(), vec![b'a'; LARGE], b"\r\n".to_vec()].concat();
    let endless = Unwelcome {
        token: &hosted.token,
        framing: "Transfer-Encoding: chunked\r\n".to_owned(),
        begun: piece,
        rest: b"0\r\n\r\n".to_vec(),
    };
    let refusals = [
        (promised("wrong", 100), (401, MISSING.to_owned())),
        (promised("wrong", LARGE), (401, MISSING.to_owned())),
        (promised(&hosted.token, LARGE), (400, TOO_LARGE.to_owned())),
        (endless, (400, format!("{TOO_LARGE}: length limit exceeded"))),
    ];
    for (Unwelcome { token, framing, begun, rest }, refusal) in refusals {
        let first = [head("POST /v1/status HTTP/1.1", token, &framing).into_bytes(), begun].concat();
        let mut stream = sent(&hosted.address, &first)?;
        let patience = stream.read_timeout()?;
        stream.set_read_timeout(Some(LOOK))?;
        let early = stream.read(&mut [0_u8; 1]).map_err(|error| error.kind());
        assert!(
            matches!(early, Err(ErrorKind::WouldBlock | ErrorKind::TimedOut)),
            "{early:?} before the end: {refusal:?}"
        );
        stream.set_read_timeout(patience)?;
        stream.write_all(&rest)?;
        assert_eq!(error_of(&drained(&stream)?)?, refusal);
    }
    Ok(())
}

#[test]
fn a_refused_caller_that_never_ends_its_body_has_its_answer_when_its_time_is_over() -> Tested {
    let waits = DoorWaits { asking: BRIEF, ..DoorWaits::default() };
    let hosted = Hosted::waiting(Rig::new()?, Arc::new(far()), waits, |_| {})?;
    let begun = format!("{}short", head("POST /v1/status HTTP/1.1", "wrong", "Content-Length: 100\r\n"));
    let refused = drained(&sent(&hosted.address, begun.as_bytes())?)?;
    assert_eq!(error_of(&refused)?, (401, MISSING.to_owned()));
    Ok(())
}
