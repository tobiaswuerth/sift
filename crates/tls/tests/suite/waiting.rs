use std::io::{self, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_testkit::clock::Still;
use sift_tls::duplex::TlsLink;
use sift_tls::link::{Hurry, Link};

use crate::duplex::{A_WHILE, Pair, Tested, heard, joined_pair, known, received, told};

const EXCHANGES: usize = 200;

#[test]
fn a_link_that_is_cut_wakes_whoever_reads_on_either_side() -> Tested {
    let Pair { near, far } = joined_pair()?;
    let soon = Some(Duration::from_secs(2));
    near.settle(soon, soon)?;
    far.settle(soon, soon)?;
    let reading = [near.clone(), far.clone()].map(|mut link| std::thread::spawn(move || link.read(&mut [0_u8; 8])));
    near.cut();
    for one in reading {
        let ended = one.join().map_err(|_broke| "a reader broke off")?;
        assert_ne!(ended.as_ref().map_err(io::Error::kind), Err(ErrorKind::TimedOut));
        assert_eq!(ended.unwrap_or(0), 0);
    }
    assert_eq!(heard(&far, 1).unwrap_or_default(), Vec::<u8>::new());
    Ok(())
}

#[test]
fn a_link_that_is_cut_ends_a_reading_that_waits_without_a_bound_for_a_side_that_stays_silent() -> Tested {
    let Pair { near, far } = joined_pair()?;
    near.settle(None, None)?;
    let (said, ended) = mpsc::channel();
    let mut waiting = near.clone();
    told(&far, b"!").join().map_err(|_broke| "the far side broke off")??;
    let reading = std::thread::spawn(move || {
        for _ in 0..2 {
            let read = waiting.read(&mut [0_u8; 8]).map_err(|error| error.kind());
            said.send(read).unwrap_or_default();
        }
    });
    assert_eq!(ended.recv_timeout(A_WHILE)?, Ok(1));
    for _ in 0..EXCHANGES {
        near.clone().write_all(b"?")?;
        assert_eq!(heard(&far, 1)?, b"?");
    }
    near.cut();
    let heard = ended.recv_timeout(A_WHILE)?;
    assert_ne!(heard, Err(ErrorKind::TimedOut));
    assert_eq!(heard.unwrap_or(0), 0);
    drop(far);
    reading.join().map_err(|_broke| "the reader broke off")?;
    Ok(())
}

#[test]
fn a_bound_that_is_set_while_a_reading_waits_without_one_ends_that_reading() -> Tested {
    let Pair { near, far } = joined_pair()?;
    near.settle(None, None)?;
    let (said, ended) = mpsc::channel();
    let mut waiting = near.clone();
    let reading = std::thread::spawn(move || {
        let read = waiting.read(&mut [0_u8; 8]).map_err(|error| error.kind());
        said.send(read).unwrap_or_default();
    });
    assert_eq!(ended.recv_timeout(Duration::from_millis(50)), Err(mpsc::RecvTimeoutError::Timeout));
    near.settle(Some(Duration::from_millis(50)), None)?;
    assert_eq!(ended.recv_timeout(A_WHILE)?, Err(ErrorKind::TimedOut));
    reading.join().map_err(|_broke| "the reader broke off")?;
    drop(far);
    Ok(())
}

#[test]
fn a_reading_in_a_hurry_waits_no_longer_than_its_deadline_leaves_it() -> Tested {
    let known = known(5)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let receiving = received(listener, known.presented);
    let still = Arc::new(Still::default());
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&still);
    let hurry = Hurry { deadline: Deadline::within(clock.as_ref(), A_WHILE), clock };
    let mut near = TlsLink::joined(TcpStream::connect(&address)?, &known.trusted, &address, hurry)?;
    let far = receiving.join().map_err(|_broke| "the far side broke off")???;
    let little = Duration::from_millis(50);
    for passed in [A_WHILE.saturating_sub(little), little] {
        still.advance(passed);
        assert_eq!(near.read(&mut [0_u8; 8]).map_err(|error| error.kind()), Err(ErrorKind::TimedOut));
    }
    drop(far);
    Ok(())
}

#[test]
fn a_reading_that_waited_long_hears_all_that_is_said_at_last() -> Tested {
    let (patient, passing) = (joined_pair()?, joined_pair()?);
    patient.near.settle(None, None)?;
    passing.near.settle(Some(Duration::from_millis(600)), None)?;
    let waiting = patient.near.clone();
    let hearing = std::thread::spawn(move || heard(&waiting, 5));
    let idled = heard(&passing.near, 1).map_err(|error| error.kind());
    assert_eq!(idled, Err(ErrorKind::TimedOut));
    told(&patient.far, b"amber").join().map_err(|_broke| "the far side broke off")??;
    assert_eq!(hearing.join().map_err(|_broke| "the reader broke off")??, b"amber");
    drop(passing.far);
    Ok(())
}

#[test]
fn a_side_that_hears_nothing_for_as_long_as_it_may_be_idle_stops_waiting() -> Tested {
    let Pair { mut near, far } = joined_pair()?;
    near.settle(Some(Duration::from_millis(50)), Some(A_WHILE))?;
    let kind = near.read(&mut [0_u8; 8]).map_err(|error| error.kind());
    assert_eq!(kind, Err(ErrorKind::TimedOut));
    far.settle(None, None)?;
    Ok(())
}

#[test]
fn a_reading_without_a_bound_ends_when_the_other_side_throws_the_link_away() -> Tested {
    let Pair { mut near, far } = joined_pair()?;
    near.settle(None, None)?;
    near.write_all(&vec![7; 40_000])?;
    assert_eq!(heard(&far, 1)?, [7]);
    drop(far);
    let ended = near.read(&mut [0_u8; 8]).map_err(|error| error.kind());
    assert_eq!(ended, Err(ErrorKind::ConnectionReset));
    Ok(())
}
