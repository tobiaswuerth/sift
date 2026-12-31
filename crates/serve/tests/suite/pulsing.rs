use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::{Asker, locked};
use sift_core::time::Clock;
use sift_engine::call::{AnswerTime, Call, Reading, Searched, Syncing, View};
use sift_engine::door::DOOR;
use sift_engine::far::{CallWait, Far};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::Reply;
use sift_serve::far::HttpFar;
use sift_testkit::clock::Still;
use sift_testkit::latch::Latch;
use sift_testkit::listen::Acceptor;
use sift_testkit::memory::Memory;
use sift_testkit::wire::Canned;

use crate::far::{remote, searched};
use crate::rig::{BRIEF, Engines, MARK, Rig, Tested, caller, door_text};

const PAST_SILENT: Duration = Duration::from_secs(11);
const PULSED_EVERY: Duration = Duration::from_millis(200);
const NEVER: Duration = Duration::from_secs(60);
const SILENT_SAID: &str = "gave no sign of life for ten seconds while the call ran: look whether the engine still \
                           runs, then ask again";
const BROKEN_OFF: &str = "broke off the call: connection closed before message completed";
const MAYBE_TAKEN_SAID: &str = "the engine may have taken the call: look at `sift status` before asking again";
const NOT_A_DOOR: &[u8] = b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n";
const OLD_DOOR: &[u8] = b"HTTP/1.1 405 Method Not Allowed\r\nServer: sift\r\nContent-Length: 0\r\n\r\n";
const LISTED: &[u8] = b"HTTP/1.1 200 OK\r\nServer: sift\r\nContent-Length: 18\r\n\r\n{\"collections\":[]}";

struct SlowDoor {
    server: Acceptor,
    calls: Arc<AtomicUsize>,
    far: HttpFar,
}

fn slow_door(pulsed: &'static [u8]) -> Result<SlowDoor, Box<dyn std::error::Error>> {
    let clock = Arc::new(Still::default());
    let ticking: Arc<dyn Clock> = Arc::<Still>::clone(&clock);
    let files = Arc::new(Memory::from(Arc::clone(&ticking)));
    let home = Home::new(Path::new("a-home-no-test-opens"), files, ticking);
    let far = HttpFar::reaching(&home, IpAddr::is_loopback, BRIEF, PULSED_EVERY);
    let (calls, answer) = (Arc::new(AtomicUsize::new(0)), Arc::new(Latch::default()));
    let counted = Arc::clone(&calls);
    let server = Acceptor::start(move |mut stream: TcpStream| {
        let mut heard = [0_u8; 4096];
        let length = stream.read(&mut heard).unwrap_or_default();
        if heard.get(..length).is_some_and(|asked| asked.starts_with(b"GET /v1/pulse ")) {
            clock.advance(PAST_SILENT);
            stream.write_all(pulsed).unwrap_or_default();
            if pulsed == OLD_DOOR {
                answer.release();
            }
            return;
        }
        counted.fetch_add(1, Ordering::SeqCst);
        if !answer.closed_after(NEVER) {
            stream.write_all(LISTED).unwrap_or_default();
        }
    })?;
    Ok(SlowDoor { server, calls, far })
}

impl SlowDoor {
    fn collections(&self) -> Result<Reply, Fault> {
        self.far.call(&remote(&self.server.address, "tok"), &Call::Collections, CallWait::WhileAlive, &Asker::default())
    }
}

#[test]
fn a_call_that_the_door_gives_no_sign_of_life_for_is_given_up_and_not_sent_again() -> Tested {
    let door = slow_door(NOT_A_DOOR)?;
    let said = format!("{} {SILENT_SAID}", door.server.address);
    assert_eq!(door.collections(), Err(Fault::Unreachable(said)));
    assert_eq!(door.calls.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn a_door_of_an_older_sift_that_knows_no_pulse_is_taken_for_a_living_one() -> Tested {
    let door = slow_door(OLD_DOOR)?;
    assert_eq!(door.collections(), Ok(Reply::Collections(Vec::new())));
    assert_eq!(door.calls.load(Ordering::SeqCst), 1);
    Ok(())
}

const TAKEN_BACK: &[u8] = b"HTTP/1.1 200 OK\r\nServer: sift\r\nContent-Length: 18\r\n\r\n{\"withdrawn\":true}";
const NO_SUCH_CALL: &[u8] = b"HTTP/1.1 404 Not Found\r\nServer: sift\r\nContent-Length: 0\r\n\r\n";

struct TakenBack {
    answered: Result<Reply, Fault>,
    asked: Vec<String>,
    address: String,
}

fn named_call(heard: &str) -> String {
    let first = heard.lines().next().unwrap_or_default().split(' ').nth(1).unwrap_or_default();
    let id = heard.lines().find_map(|line| line.to_ascii_lowercase().strip_prefix("sift-call: ").map(str::to_owned));
    format!("{first} {}", id.map_or(0, |id| id.len()))
}

fn taken_back(told: &'static [u8]) -> Result<TakenBack, Box<dyn std::error::Error>> {
    let ticking: Arc<dyn Clock> = Arc::new(Still::default());
    let files = Arc::new(Memory::from(Arc::clone(&ticking)));
    let home = Home::new(Path::new("a-home-no-test-opens"), files, ticking);
    let far = HttpFar::reaching(&home, IpAddr::is_loopback, BRIEF, PULSED_EVERY);
    let (asker, held, seen) = (Asker::default(), Arc::new(Latch::default()), Arc::new(Mutex::new(Vec::new())));
    let (leaving, holding, noted) = (asker.clone(), Arc::clone(&held), Arc::clone(&seen));
    let server = Acceptor::start(move |mut stream: TcpStream| {
        let mut heard = [0_u8; 4096];
        let length = stream.read(&mut heard).unwrap_or_default();
        let text = String::from_utf8_lossy(heard.get(..length).unwrap_or_default()).into_owned();
        locked(&noted).push(named_call(&text));
        if text.starts_with("POST /v1/withdraw ") {
            stream.write_all(told).unwrap_or_default();
            holding.release();
        } else {
            leaving.leave();
            holding.closed_after(NEVER);
        }
    })?;
    let answered = far.call(&remote(&server.address, "tok"), &Call::Collections, CallWait::WhileAlive, &asker);
    let calls = locked(&seen).clone();
    Ok(TakenBack { answered, asked: calls, address: server.address })
}

#[test]
fn a_call_whose_asker_leaves_is_taken_back_at_the_door_by_its_id_and_says_so() -> Tested {
    let TakenBack { answered, asked, address } = taken_back(TAKEN_BACK)?;
    let said = format!("the call to {address} was taken back by whoever asked");
    assert_eq!(answered, Err(Fault::Failed(said)));
    assert_eq!(asked, ["/v1/collections 48", "/v1/withdraw 48"]);
    Ok(())
}

#[test]
fn a_door_that_does_not_take_the_withdrawal_is_named_as_one_that_ends_the_call_by_itself() -> Tested {
    let TakenBack { answered, address, .. } = taken_back(NO_SUCH_CALL)?;
    let said = format!(
        "the call to {address} was taken back by whoever asked, and {address} could not be told so: it ends the call by \
         itself"
    );
    assert_eq!(answered, Err(Fault::Failed(said)));
    Ok(())
}

struct CutCall {
    answered: Result<Reply, Fault>,
    started: usize,
    address: String,
}

fn broken_off(call: &Call) -> Result<CutCall, Box<dyn std::error::Error>> {
    let breaking = Canned::marked(MARK, Vec::new(), Duration::ZERO)?;
    let rig = Rig::seeded()?;
    rig.home.put(DOOR, door_text(&breaking.address, "ours").as_bytes())?;
    let engines = Engines::new();
    let answered = caller(&rig.home, &engines).call(call);
    Ok(CutCall { answered, started: engines.started(), address: breaking.address.clone() })
}

#[test]
fn a_sync_and_a_load_that_broke_off_after_they_were_sent_are_told_and_not_made_again() -> Tested {
    let syncing = Call::Sync(Syncing { collections: Vec::new(), answer: Some(AnswerTime::OnceDone) });
    for call in [syncing, Call::Load(NEVER)] {
        let CutCall { answered, started, address } = broken_off(&call)?;
        let said = format!("{address} {BROKEN_OFF}: {MAYBE_TAKEN_SAID}");
        assert_eq!((answered, started), (Err(Fault::Unreachable(said)), 0), "{}", call.name());
    }
    Ok(())
}

#[test]
fn a_search_a_read_a_listing_and_a_status_that_broke_off_are_made_again_and_a_stop_has_stopped() -> Tested {
    let search = Call::Search(Searched { collections: vec!["alpha".to_owned()], ..searched() });
    let pointers = vec!["alpha/vpn.md".to_owned()];
    let read = Call::Read(Reading { pointers, size: 100, shape: View::Lines, fields: Vec::new() });
    for (call, fresh) in [(search, 1), (read, 1), (Call::Collections, 1), (Call::Status, 1), (Call::Stop, 0)] {
        let CutCall { answered, started, .. } = broken_off(&call)?;
        let again = answered.map(|reply| {
            matches!(
                reply,
                Reply::Answer(_)
                    | Reply::Documents(_)
                    | Reply::Collections(_)
                    | Reply::Status(_)
                    | Reply::Stopping { .. }
            )
        });
        assert_eq!((again, started), (Ok(true), fresh), "{}", call.name());
    }
    Ok(())
}
