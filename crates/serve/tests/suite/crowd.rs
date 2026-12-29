use std::io::{self, ErrorKind, Read};
use std::net::{IpAddr, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::thread;
use std::time::Duration;

use sift_core::held::{Asker, locked};
use sift_core::time::Clock;
use sift_engine::access::Rights;
use sift_engine::call::{Call, Reading, View};
use sift_engine::config::{Origin, Remote};
use sift_engine::engine::Engine;
use sift_engine::far::{CallWait, Far};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::{Described, Field, Reply};
use sift_reach::dial::Dialer;
use sift_reach::exchange::{Header, Outgoing, Patience, Responded, responded};
use sift_serve::client::Caller;
use sift_serve::host::{DoorWaits, Given as Opened, Host};
use sift_testkit::clock::{Still, until};
use sift_testkit::latch::Latch;
use sift_testkit::wire::{Fixed, request};
use sift_tls::trust::Trusted;

use crate::accept::{PATIENCE, far_rig};
use crate::far::{remote, route};
use crate::raw::{answer, drained, head, sent, talked};
use crate::rig::{ANY_PORT, Engines, Given, Hosted, Rig, Tested, at, caller, door_of, granted, json, options};
use crate::secure::{HOST, laid, papers};

const MOST_CALLS: usize = 64;
const MOST_CONNECTIONS: usize = 256;
const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_millis(100);
const SECRET: &str = "net-secret";
const SHOUT: usize = 16 << 20;
const TAKING: Duration = Duration::from_millis(300);
const REST: Duration = Duration::from_millis(40);
const RESTS: u32 = 9;
const PART: u64 = 1 << 20;

fn silent(address: &str, count: usize) -> io::Result<Vec<TcpStream>> {
    (0..count).map(|_| TcpStream::connect(address)).collect()
}

#[test]
fn silent_peers_on_the_network_shut_out_neither_the_local_caller_nor_one_with_a_token() -> Tested {
    let hosted = Hosted::doored()?;
    let listen = hosted.network()?;
    let named = Given { name: "remote", collections: &["alpha"], rights: Rights::default(), secret: SECRET };
    granted(&hosted.rig.home, &named)?;
    let _silent = silent(&listen, MOST_CALLS)?;
    assert_eq!(request(&listen, "/v1/collections", Some(SECRET), "{}")?.status, 200);
    assert_eq!(hosted.post("/v1/collections", "{}")?.status, 200);
    Ok(())
}

#[test]
fn a_caller_past_two_hundred_and_fifty_six_connections_is_told_to_try_again_by_a_door_that_shows_its_mark() -> Tested {
    let rig = Rig::seeded()?;
    let engine = rig.engine()?;
    let waits = DoorWaits { asking: LONG, drain: SHORT, ..DoorWaits::default() };
    let _host = Host::open_given(&engine, Opened { waits, ..Opened::loopback()? })?;
    let (address, token) = door_of(&rig.home)?;
    let _held = silent(&address, MOST_CONNECTIONS)?;
    assert_turned_away(&address, &token)?;
    let (engines, begun) = (Engines::new(), rig.home.clock.now());
    let busy = Fault::Unreachable("too many calls at once: try again".to_owned());
    assert_eq!(caller(&rig.home, &engines).call(&Call::Status), Err(busy.clone()));
    assert_eq!(caller(&rig.home, &engines).reach(&Call::Stop), Err(busy));
    assert_eq!((engines.started(), rig.home.clock.now()), (0, begun));
    Ok(())
}

#[test]
fn a_connection_past_twice_two_hundred_and_fifty_six_is_closed_at_once_and_unanswered() -> Tested {
    let rig = Rig::seeded()?;
    let engine = rig.engine()?;
    let waits = DoorWaits { asking: LONG, drain: SHORT, ..DoorWaits::default() };
    let _host = Host::open_given(&engine, Opened { waits, ..Opened::loopback()? })?;
    let (address, _) = door_of(&rig.home)?;
    let mut held = silent(&address, MOST_CONNECTIONS * 2)?;
    assert_eq!(drained(&TcpStream::connect(&address)?)?, Vec::<u8>::new());
    let last = held.last_mut().ok_or("a connection")?;
    last.set_nonblocking(true)?;
    assert_eq!(last.read(&mut [0_u8; 1]).map_err(|error| error.kind()), Err(ErrorKind::WouldBlock));
    Ok(())
}

#[derive(Default)]
struct Gathering {
    reads: AtomicUsize,
    released: Latch,
}

impl Far for Gathering {
    fn call(&self, _: &Remote, call: &Call, _: CallWait, _: &Asker) -> Result<Reply, Fault> {
        if matches!(call, Call::Read(_)) {
            self.reads.fetch_add(1, Ordering::SeqCst);
            assert!(!self.released.closed_after(LONG), "the reads were never released");
        }
        Err(Fault::Unreachable("nobody is there".to_owned()))
    }
}

fn crowded(gathering: &Gathering, address: &str, token: &str) -> Result<Vec<TcpStream>, Box<dyn std::error::Error>> {
    let body = "{\"pointers\": [\"far/a.md\"]}";
    let ask =
        format!("{}{body}", head("POST /v1/read HTTP/1.1", token, &format!("Content-Length: {}\r\n", body.len())));
    let calls = (0..MOST_CALLS).map(|_| sent(address, ask.as_bytes())).collect::<Result<_, _>>()?;
    until(|| gathering.reads.load(Ordering::SeqCst) == MOST_CALLS);
    Ok(calls)
}

fn assert_turned_away(address: &str, token: &str) -> Tested {
    let refused = request(address, "/v1/status", Some(token), "{}")?;
    let said = at(&json(&refused.body)?, "/error");
    assert_eq!((refused.status, said.as_str()), (503, "too many calls at once: try again"));
    Ok(())
}

#[test]
fn a_call_whose_caller_hung_up_keeps_its_place_until_it_has_ended() -> Tested {
    let (rig, gathering) = (far_rig()?, Arc::new(Gathering::default()));
    let engine = rig.engine_with(Arc::<Gathering>::clone(&gathering))?;
    let _host = Host::open(&engine)?;
    let (address, token) = door_of(&rig.home)?;
    drop(crowded(&gathering, &address, &token)?);
    for _ in 0..MOST_CALLS {
        assert_turned_away(&address, &token)?;
    }
    let shown = answer(&talked(&address, b"GET /v1/mark HTTP/1.1\r\nHost: x\r\n\r\n")?);
    assert_eq!((shown.status, at(&json(&shown.body)?, "/mark").len()), (200, 48));
    gathering.released.release();
    until(|| request(&address, "/v1/status", Some(&token), "{}").is_ok_and(|answered| answered.status == 200));
    Ok(())
}

#[test]
fn sixty_four_calls_at_once_are_served_and_of_the_next_ones_only_a_stop() -> Tested {
    let (rig, gathering) = (far_rig()?, Arc::new(Gathering::default()));
    let engine = rig.engine_with(Arc::<Gathering>::clone(&gathering))?;
    let _host = Host::open(&engine)?;
    let (address, token) = door_of(&rig.home)?;
    let calls = crowded(&gathering, &address, &token)?;
    assert_turned_away(&address, &token)?;
    assert_eq!(request(&address, "/v1/stop", Some("another"), "{}")?.status, 401);
    assert!(!engine.halt().asked(Duration::ZERO));
    let stopped = request(&address, "/v1/stop", Some(&token), "{}")?;
    assert_eq!((stopped.status, engine.halt().asked(Duration::ZERO)), (200, true));
    gathering.released.release();
    for call in calls {
        assert_eq!(answer(&drained(&call)?).status, 200);
    }
    until(|| request(&address, "/v1/status", Some(&token), "{}").is_ok_and(|answered| answered.status == 200));
    Ok(())
}

#[test]
fn a_stop_by_a_token_that_may_not_stop_needs_a_place_like_any_other_call() -> Tested {
    let gathering = Arc::new(Gathering::default());
    let hosted = Hosted::faring(Arc::<Gathering>::clone(&gathering), |config| {
        config.listen = Some(ANY_PORT.to_owned());
        config.collections.insert("far".to_owned(), Origin::Remote(remote("127.0.0.1:1", "t")));
    })?;
    granted(
        &hosted.rig.home,
        &Given { name: "far", collections: &["far"], rights: Rights::default(), secret: SECRET },
    )?;
    let listen = hosted.network()?;
    let calls = crowded(&gathering, &listen, SECRET)?;
    assert_eq!(request(&listen, "/v1/stop", Some(SECRET), "{}")?.status, 503);
    gathering.released.release();
    for call in calls {
        assert_eq!(answer(&drained(&call)?).status, 200);
    }
    Ok(())
}

struct Shouting;

impl Far for Shouting {
    fn call(&self, _: &Remote, _: &Call, _: CallWait, _: &Asker) -> Result<Reply, Fault> {
        let loud = Field { name: "a".repeat(SHOUT), ..Field::default() };
        let shouted = Described { name: "docs".to_owned(), fields: vec![loud], ..Described::default() };
        Ok(Reply::Collections(vec![shouted]))
    }
}

struct Shouted {
    rig: Rig,
    host: Host,
    answered: Responded,
}

impl Shouted {
    fn begin(taking: Duration) -> Result<Self, Box<dyn std::error::Error>> {
        let rig = Rig::new()?;
        let shown = papers(1, HOST);
        let mut config = rig.notes()?;
        config.listen = Some(ANY_PORT.to_owned());
        config.certificate = Some(laid(&rig, "door.pem", &shown.certificate)?);
        config.key = Some(laid(&rig, "door.key", &shown.key)?);
        config.collections.insert("far".to_owned(), Origin::Remote(remote("127.0.0.1:1", "t")));
        rig.home.write(&config)?;
        let engine = rig.engine_with(Arc::new(Shouting))?;
        let waits = DoorWaits { taking, drain: LONG, ..DoorWaits::default() };
        let host = Host::open_given(&engine, Opened { waits, ..Opened::loopback()? })?;
        let listen = host.network().ok_or("no network door")?.to_string();
        let named = Given { name: "remote", collections: &["far"], rights: Rights::default(), secret: SECRET };
        granted(&rig.home, &named)?;
        let trusted = Trusted::read(shown.certificate.as_bytes(), "door.pem".as_ref())?;
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let bearer = format!("Bearer {SECRET}");
        let headers = [Header { name: "authorization", value: &bearer }];
        let path = "/v1/collections";
        let asked = Outgoing { address: &listen, host: &listen, path, headers: &headers, posted: Some(b"{}") };
        let patience = Patience { reach: PATIENCE, greeting: PATIENCE, answer: LONG };
        let vouching = |_: IpAddr| Ok(Some(trusted.clone()));
        let answered =
            responded(&Dialer::timed(clock), &asked, patience, &vouching).map_err(|_unanswered| "no answer")?;
        assert_eq!(answered.status(), 200);
        Ok(Self { rig, host, answered })
    }
}

#[test]
fn a_caller_that_takes_nothing_of_its_answer_is_cut_off() -> Tested {
    let Shouted { rig: _rig, host, answered } = Shouted::begin(SHORT)?;
    host.close()?;
    assert_eq!(answered.whole(SHOUT * 2).map(|read| read.len()).ok(), None);
    Ok(())
}

#[test]
fn a_caller_that_rests_between_the_parts_of_its_answer_gets_it_whole_however_long_it_takes_in_all() -> Tested {
    let Shouted { rig: _rig, host, mut answered } = Shouted::begin(TAKING)?;
    let (promised, resting) = (answered.promised(), Latch::default());
    let mut taken = 0;
    for _ in 0..RESTS {
        assert!(resting.closed_after(REST));
        taken += io::copy(&mut answered.by_ref().take(PART), &mut io::sink())?;
    }
    assert_eq!(taken, u64::from(RESTS) * PART);
    taken += io::copy(&mut answered, &mut io::sink())?;
    assert_eq!(taken, promised);
    host.close()?;
    Ok(())
}

#[test]
fn a_call_that_comes_while_another_starts_the_engine_waits_for_the_door_and_not_for_the_others_answer() -> Tested {
    let rig = far_rig()?;
    let gathering = Arc::new(Gathering::default());
    let (told, heard) = channel();
    let shared: Arc<OnceLock<Weak<Caller>>> = Arc::default();
    let (known, files) = (Arc::clone(&shared), Arc::clone(&rig.files));
    let (far, engines): (Arc<dyn Far>, _) = (Arc::<Gathering>::clone(&gathering), Mutex::new(Vec::new()));
    let start = move |home: &Home| {
        let other = known.get().and_then(Weak::upgrade).ok_or_else(|| Fault::failed("no caller"))?;
        let (told, before) = (told.clone(), files.faults.reads());
        thread::spawn(move || told.send(other.call(&Call::Status).is_ok()));
        until(|| files.faults.reads() > before);
        let engine = Arc::new(Engine::open(home.clone(), options(), Arc::clone(&far))?);
        let host = Host::open(&engine)?;
        locked(&engines).push((engine, host));
        Ok(())
    };
    let first = Arc::new(Caller::new(rig.home, Arc::new(start)));
    shared.set(Arc::downgrade(&first)).map_err(|_set| "a second caller")?;
    let long = Call::Read(Reading {
        pointers: vec!["far/a.md".to_owned()],
        size: 100,
        shape: View::Lines,
        fields: Vec::new(),
    });
    let waiting = thread::spawn(move || first.call(&long).is_ok());
    assert_eq!(heard.recv_timeout(PATIENCE), Ok(true));
    assert!(!waiting.is_finished());
    gathering.released.release();
    assert_eq!(waiting.join().ok(), Some(true));
    Ok(())
}

#[test]
fn a_page_that_a_remote_answers_is_cut_short_and_pushes_no_hit_out_of_the_answer() -> Tested {
    let page = format!("<html>{}</html>", "a".repeat(1 << 20));
    let server = Fixed::start(vec![route("/v1/search", 502, &page)])?;
    let address = server.address;
    let hosted = Hosted::over(|config| {
        config.collections.insert("far".to_owned(), Origin::Remote(remote(&address, "t")));
    })?;
    let (status, found) = hosted.value("/v1/search", "{\"query\": \"wireguard\"}")?;
    let hits = found.pointer("/hits").and_then(serde_json::Value::as_array).map(Vec::len);
    assert_eq!((status, hits), (200, Some(2)));
    let said = format!("far was left out: <html>{}…", "a".repeat(194));
    assert_eq!(at(&found, "/partial"), said);
    Ok(())
}

#[test]
fn a_door_with_every_place_taken_still_answers_its_pulse() -> Tested {
    let (rig, gathering) = (far_rig()?, Arc::new(Gathering::default()));
    let engine = rig.engine_with(Arc::<Gathering>::clone(&gathering))?;
    let _host = Host::open(&engine)?;
    let (address, token) = door_of(&rig.home)?;
    let calls = crowded(&gathering, &address, &token)?;
    assert_turned_away(&address, &token)?;
    let shown = answer(&talked(&address, b"GET /v1/pulse HTTP/1.1\r\nHost: x\r\n\r\n")?);
    assert_eq!((shown.status, shown.body), (200, Vec::new()));
    gathering.released.release();
    for call in calls {
        assert_eq!(answer(&drained(&call)?).status, 200);
    }
    Ok(())
}
