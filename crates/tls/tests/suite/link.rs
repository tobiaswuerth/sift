use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::time::Duration;

use sift_tls::link::{Link, PlainLink};

use crate::duplex::{A_WHILE, Tested};

const BRIEF: Duration = Duration::from_millis(50);
const SOON: Duration = Duration::from_secs(3);
const PIECE: usize = 1 << 20;
const PIECES: usize = 256;

struct PlainPair {
    near: PlainLink,
    far: TcpStream,
}

fn plain_pair() -> std::io::Result<PlainPair> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let far = TcpStream::connect(listener.local_addr()?)?;
    far.set_read_timeout(Some(A_WHILE))?;
    Ok(PlainPair { near: PlainLink::over(listener.accept()?.0), far })
}

#[test]
fn a_bound_put_on_a_plain_link_and_lifted_from_it_holds_for_every_copy_of_it() -> Tested {
    let PlainPair { near, mut far } = plain_pair()?;
    let mut reading = near.clone();
    near.settle(Some(BRIEF), None)?;
    assert_eq!(reading.read(&mut [0_u8; 1]).map_err(|error| error.kind()), Err(ErrorKind::TimedOut));
    near.settle(None, None)?;
    let (said, ended) = mpsc::channel();
    let waiting = std::thread::spawn(move || {
        let read = reading.read(&mut [0_u8; 8]).map_err(|error| error.kind());
        said.send(read).unwrap_or_default();
    });
    assert_eq!(ended.recv_timeout(BRIEF.saturating_mul(3)), Err(mpsc::RecvTimeoutError::Timeout));
    far.write_all(b"late")?;
    assert_eq!(ended.recv_timeout(SOON)?, Ok(4));
    waiting.join().map_err(|_broke| "the reader broke off")?;
    Ok(())
}

#[test]
fn a_plain_link_whose_other_side_takes_nothing_gives_up_writing_says_no_more_and_hears_on() -> Tested {
    let PlainPair { near, mut far } = plain_pair()?;
    let (mut writing, mut hearing) = (near.clone(), near.clone());
    near.settle(Some(SOON), Some(BRIEF))?;
    let piece = vec![0_u8; PIECE];
    let failed = (0..PIECES).find_map(|_| writing.write_all(&piece).err());
    assert_eq!(failed.map(|error| error.kind()), Some(ErrorKind::TimedOut));
    let after = writing.write_all(b"after a hole").map_err(|error| error.kind());
    assert_ne!(after, Err(ErrorKind::TimedOut));
    assert_ne!(after, Ok(()));
    far.write_all(b"last words")?;
    let mut heard = [0_u8; 10];
    hearing.read_exact(&mut heard)?;
    assert_eq!(&heard, b"last words");
    Ok(())
}

#[test]
fn a_plain_link_that_is_cut_ends_a_reading_that_waits_without_a_bound_for_a_side_that_stays_silent() -> Tested {
    let PlainPair { near, mut far } = plain_pair()?;
    let mut waiting = near.clone();
    let (said, ended) = mpsc::channel();
    far.write_all(b"!")?;
    let reading = std::thread::spawn(move || {
        for _ in 0..2 {
            let read = waiting.read(&mut [0_u8; 8]).map_err(|error| error.kind());
            said.send(read).unwrap_or_default();
        }
    });
    assert_eq!(ended.recv_timeout(SOON)?, Ok(1));
    assert_eq!(ended.recv_timeout(BRIEF), Err(mpsc::RecvTimeoutError::Timeout));
    near.cut();
    assert_eq!(ended.recv_timeout(SOON)?, Ok(0));
    reading.join().map_err(|_broke| "the reader broke off")?;
    assert_eq!(far.read(&mut [0_u8; 8])?, 0);
    Ok(())
}
