use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

use sift_reach::dial::Dialer;

type Tested = Result<(), Box<dyn std::error::Error>>;

const DIALLERS: usize = 32;
const DIALS_EACH: usize = 8;
const REACH: Duration = Duration::from_secs(5);
const LAST: &[u8] = b"last";

fn ended_ones(listener: &TcpListener) -> io::Result<usize> {
    let mut ended = 0_usize;
    loop {
        let (mut stream, _peer) = listener.accept()?;
        let mut rest = Vec::new();
        let whole = stream.read_to_end(&mut rest).is_ok();
        if rest == LAST {
            return Ok(ended);
        }
        ended = ended.saturating_add(usize::from(whole && rest.is_empty()));
    }
}

fn shut_ones(address: &str) -> usize {
    let dialer = Dialer::default();
    let shut = |_: usize| {
        let stream = dialer.connected(address, REACH).ok()?;
        let copy = stream.try_clone().ok()?;
        copy.shutdown(Shutdown::Both).ok()
    };
    (0..DIALS_EACH).filter_map(shut).count()
}

#[test]
fn every_connection_dialled_beside_many_others_is_shut_down_through_a_copy_at_once() -> Tested {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let heard = thread::spawn(move || ended_ones(&listener));
    let dialling = |_: usize| {
        let at = address.clone();
        thread::spawn(move || shut_ones(&at))
    };
    let diallers: Vec<thread::JoinHandle<usize>> = (0..DIALLERS).map(dialling).collect();
    let mut shut = 0_usize;
    for one in diallers {
        shut = shut.saturating_add(one.join().unwrap_or(0));
    }
    TcpStream::connect(&address)?.write_all(LAST)?;
    let ended = heard.join().map_err(|_broke| "the listener broke off")??;
    assert_eq!(shut, DIALLERS * DIALS_EACH);
    assert_eq!(ended, DIALLERS * DIALS_EACH);
    Ok(())
}
