use std::io;
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::thread;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_engine::call::Call;
use sift_engine::door::DOOR;
use sift_engine::engine::Engine;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::Reply;
use sift_reach::dial::Dialer;
use sift_reach::exchange::{Outgoing, Patience, responded};
use sift_serve::client::{Caller, MARK_ANSWER};
use sift_serve::far::HttpFar;
use sift_serve::host::Host;
use sift_testkit::clock::{Eventful, Still, until};
use sift_testkit::listen::Acceptor;
use sift_testkit::memory::Memory;
use sift_testkit::wire::{Canned, Fixed, Route, Seen};
use sift_tls::trust::Trusted;

use crate::raw::{answer, talked};
use crate::rig::{Engines, Hosted, MARK, Rig, Tested, at, caller, door_of, door_text, json, options};
use crate::secure::{HOST, TLS_ONLY, papers, secured};
use crate::successor::still_held;

const HELD_OPEN: Duration = Duration::from_secs(30);
const PATIENCE: Duration = Duration::from_secs(4);
const SHORT: Duration = Duration::from_millis(100);
const REACH: Duration = Duration::from_secs(20);
const ASKING: &[u8] = b"GET /v1/mark HTTP/1.1\r\nHost: x\r\n\r\n";

type Outcome = Result<Reply, Fault>;

const fn counted(reply: &Reply) -> usize {
    if let Reply::Collections(listed) = reply { listed.len() } else { 0 }
}

#[test]
fn a_door_that_another_homes_engine_holds_by_now_is_replaced_and_never_sees_the_token() -> Tested {
    let theirs = Route { path: "/v1/mark", status: 200, body: "{\"mark\":\"theirs\"}".to_owned() };
    let other = Fixed::start(vec![theirs])?;
    let rig = Rig::seeded()?;
    rig.home.put(DOOR, door_text(&other.address, "ours").as_bytes())?;
    let engines = Engines::new();
    assert_eq!(counted(&caller(&rig.home, &engines).call(&Call::Collections)?), 2);
    assert_eq!(engines.started(), 1);
    let asked = Seen { path: "/v1/mark".to_owned(), bearer: String::new(), answer: None, body: String::new() };
    assert_eq!(other.seen(), [asked]);
    let hosted = Hosted::filed(&[("a.md", "amber")])?;
    let beside = Rig::seeded()?;
    beside.home.put(DOOR, door_text(&hosted.address, "ours").as_bytes())?;
    assert_eq!(counted(&caller(&beside.home, &engines).call(&Call::Collections)?), 2);
    assert_ne!(door_of(&beside.home)?.0, hosted.address);
    Ok(())
}

#[test]
fn a_program_that_takes_the_call_and_says_nothing_is_given_up_after_the_time_for_a_mark() -> Tested {
    assert_eq!(MARK_ANSWER, Duration::from_secs(2));
    let silent = Canned::start(Vec::new(), HELD_OPEN)?;
    let rig = Rig::seeded()?;
    rig.home.put(DOOR, door_text(&silent.address, "ours").as_bytes())?;
    let engines = Engines::new();
    let calling = Caller::asking(rig.home.clone(), engines.starter(), SHORT);
    assert_eq!(counted(&calling.call(&Call::Collections)?), 2);
    assert_eq!(engines.started(), 1);
    assert_ne!(door_of(&rig.home)?.0, silent.address);
    Ok(())
}

#[test]
fn a_program_that_took_the_port_after_the_mark_was_shown_is_not_taken_for_the_engine() -> Tested {
    let unsigned = b"HTTP/1.1 200 OK\r\nContent-Length: 18\r\n\r\n{\"collections\":[]}";
    let taken = Canned::marked(MARK, unsigned.to_vec(), Duration::ZERO)?;
    let rig = Rig::seeded()?;
    rig.home.put(DOOR, door_text(&taken.address, "ours").as_bytes())?;
    let engines = Engines::new();
    assert_eq!(counted(&caller(&rig.home, &engines).call(&Call::Collections)?), 2);
    assert_eq!(engines.started(), 1);
    Ok(())
}

#[test]
fn each_host_draws_a_mark_of_its_own_and_shows_it_to_who_asks_on_this_machine_alone() -> Tested {
    let (first, second) = (Hosted::doored()?, Hosted::new()?);
    let mark = |hosted: &Hosted| -> Result<String, Box<dyn std::error::Error>> {
        let kept = at(&json(&hosted.rig.home.get(DOOR)?.ok_or("a door file")?)?, "/mark");
        let shown = answer(&talked(&hosted.address, ASKING)?);
        assert_eq!((shown.status, at(&json(&shown.body)?, "/mark")), (200, kept.clone()));
        Ok(kept)
    };
    let marks = [mark(&first)?, mark(&second)?];
    assert_eq!(marks.each_ref().map(String::len), [48, 48]);
    assert_ne!(marks[0], marks[1]);
    assert_ne!(marks[0], first.token);
    let outward = answer(&talked(&first.network()?, ASKING)?);
    assert_eq!((outward.status, outward.text().contains(&marks[0])), (405, false));
    Ok(())
}

fn relayed(near: &TcpStream, address: &str) -> io::Result<()> {
    let far = TcpStream::connect(address)?;
    thread::scope(|scope| {
        scope.spawn(|| io::copy(&mut &*near, &mut &far).and_then(|_| far.shutdown(Shutdown::Write)));
        io::copy(&mut &far, &mut &*near)
    })?;
    near.shutdown(Shutdown::Both)
}

#[test]
fn a_door_that_drops_calls_is_asked_again_while_its_engine_holds_the_home() -> Tested {
    let rig = Rig::seeded()?;
    let engine = rig.engine()?;
    let _host = Host::open(&engine)?;
    let (address, _) = door_of(&rig.home)?;
    let (served, dropped) = (address.clone(), AtomicUsize::new(0));
    let relay = Acceptor::start(move |stream| {
        if dropped.fetch_add(1, Ordering::SeqCst) >= 3 {
            relayed(&stream, &served).ok();
        }
    })?;
    let kept = String::from_utf8(rig.home.get(DOOR)?.ok_or("a door file")?)?;
    rig.home.put(DOOR, kept.replace(&address, &relay.address).as_bytes())?;
    let (engines, begun) = (Engines::new(), rig.home.clock.now());
    assert_eq!(counted(&caller(&rig.home, &engines).call(&Call::Collections)?), 2);
    assert_eq!((engines.started(), rig.home.clock.now().since(begun)), (0, Duration::from_millis(150)));
    Ok(())
}

const STRIDE: u32 = 40;

#[derive(Default)]
struct Striding(Still);

impl Clock for Striding {
    fn now(&self) -> Moment {
        self.0.now()
    }

    fn rest(&self, span: Duration) {
        self.0.rest(span.saturating_mul(STRIDE));
    }
}

#[test]
fn an_engine_whose_door_drops_every_call_is_not_taken_for_an_older_sift() -> Tested {
    let rig = Rig::seeded()?;
    let _engine = rig.engine()?;
    let dropping = Acceptor::start(drop)?;
    rig.home.put(DOOR, door_text(&dropping.address, "t").as_bytes())?;
    let home = Home::new(&rig.home.folder, Arc::<Memory>::clone(&rig.files), Arc::new(Striding::default()));
    let (engines, begun) = (Engines::new(), home.clock.now());
    let folder = rig.home.folder.display();
    let said = format!("an engine holds {folder}, and its door did not answer: try again in a moment");
    assert_eq!(caller(&home, &engines).call(&Call::Status), Err(Fault::Unreachable(said)));
    assert_eq!((engines.started(), home.clock.now().since(begun)), (0, REACH));
    Ok(())
}

struct StartedLate {
    early: Result<Option<Outcome>, RecvTimeoutError>,
    second: Receiver<Option<Outcome>>,
    _host: Host,
}

#[derive(Clone, Default)]
struct Shared(Arc<OnceLock<Weak<Caller>>>);

impl Shared {
    fn of(&self, calling: Caller) -> Result<Arc<Caller>, &'static str> {
        let calling = Arc::new(calling);
        self.0.set(Arc::downgrade(&calling)).map_err(|_set| "a second caller")?;
        Ok(calling)
    }

    fn asked_beside(&self) -> Receiver<Option<Outcome>> {
        let (known, (told, heard)) = (self.clone(), channel());
        thread::spawn(move || {
            let other = known.0.get().and_then(Weak::upgrade);
            told.send(other.map(|other| other.call(&Call::Status))).is_ok()
        });
        heard
    }
}

#[test]
fn calls_of_one_process_wait_for_a_held_home_side_by_side_and_not_one_after_another() -> Tested {
    let rig = Rig::seeded()?;
    let _ending = rig.engine()?;
    let (shared, second) = (Shared::default(), Arc::new(Mutex::new(Err(RecvTimeoutError::Timeout))));
    let (beside, kept) = (shared.clone(), Arc::clone(&second));
    let event = move || *locked(&kept) = beside.asked_beside().recv_timeout(PATIENCE);
    let home = Home { clock: Arc::new(Eventful::at_first_rest(Box::new(event))), ..rig.home };
    let first = shared.of(caller(&home, &Engines::new()))?.call(&Call::Status);
    let said = still_held(&home);
    assert_eq!(*locked(&second), Ok(Some(Err(Fault::Unreachable(said.clone())))));
    assert_eq!(first, Err(Fault::Unreachable(said)));
    Ok(())
}

#[test]
fn a_call_that_comes_while_an_engine_is_being_started_waits_for_that_start_however_long_it_takes() -> Tested {
    let rig = Rig::seeded()?;
    let (shared, asked) = (Shared::default(), Arc::new(Mutex::new(None)));
    let (beside, kept, files) = (shared.clone(), Arc::clone(&asked), Arc::clone(&rig.files));
    let start = move |home: &Home| {
        let engine = Arc::new(Engine::open(home.clone(), options(), Arc::new(HttpFar::new(home)))?);
        let before = files.faults.reads();
        let second = beside.asked_beside();
        until(|| files.faults.reads() > before);
        home.clock.rest(REACH);
        let early = second.recv_timeout(SHORT);
        *locked(&kept) = Some(StartedLate { early, second, _host: Host::open(&engine)? });
        Ok(())
    };
    let first = shared.of(Caller::new(rig.home, Arc::new(start)))?.call(&Call::Status);
    assert!(matches!(first, Ok(Reply::Status(_))), "{first:?}");
    let StartedLate { early, second, _host } = locked(&asked).take().ok_or("a start")?;
    assert_eq!(early, Err(RecvTimeoutError::Timeout));
    let answered = second.recv_timeout(PATIENCE)?;
    assert!(matches!(answered, Some(Ok(Reply::Status(_)))), "{answered:?}");
    Ok(())
}

#[test]
fn a_call_that_waited_for_a_start_whose_engine_is_gone_again_starts_one_itself() -> Tested {
    let rig = Rig::seeded()?;
    let gone = Acceptor::start(drop)?;
    let (shared, engines, starts) = (Shared::default(), Engines::new(), Arc::new(AtomicUsize::new(0)));
    let (beside, counting, files, living) =
        (shared.clone(), Arc::clone(&starts), Arc::clone(&rig.files), engines.starter());
    let (left, asked) = (door_text(&gone.address, "t"), Arc::new(Mutex::new(None)));
    let kept = Arc::clone(&asked);
    let start = move |home: &Home| {
        if counting.fetch_add(1, Ordering::SeqCst) > 0 {
            return living(home);
        }
        let before = files.faults.reads();
        *locked(&kept) = Some(beside.asked_beside());
        until(|| files.faults.reads() > before);
        home.put(DOOR, left.as_bytes())
    };
    let _first = shared.of(Caller::new(rig.home, Arc::new(start)))?.call(&Call::Status);
    let second = locked(&asked).take().ok_or("a second call")?.recv_timeout(PATIENCE)?;
    assert!(matches!(second, Some(Ok(Reply::Status(_)))), "{second:?}");
    assert_eq!((starts.load(Ordering::SeqCst), engines.started()), (2, 1));
    Ok(())
}

#[test]
fn a_start_that_fails_is_told_to_the_calls_that_came_meanwhile_and_not_tried_again_for_each() -> Tested {
    let rig = Rig::seeded()?;
    let (shared, starts) = (Shared::default(), Arc::new(AtomicUsize::new(0)));
    let (beside, counting, files) = (shared.clone(), Arc::clone(&starts), Arc::clone(&rig.files));
    let asked = Arc::new(Mutex::new(None));
    let kept = Arc::clone(&asked);
    let start = move |_: &Home| {
        if counting.fetch_add(1, Ordering::SeqCst) == 0 {
            let before = files.faults.reads();
            *locked(&kept) = Some(beside.asked_beside());
            until(|| files.faults.reads() > before);
        }
        Err(Fault::Failed("no process".to_owned()))
    };
    let first = shared.of(Caller::new(rig.home, Arc::new(start)))?;
    let failed = Err(Fault::Failed("no process".to_owned()));
    assert_eq!(first.call(&Call::Status), failed);
    let second = locked(&asked).take().ok_or("a second call")?.recv_timeout(PATIENCE)?;
    assert_eq!((second, starts.load(Ordering::SeqCst)), (Some(failed.clone()), 1));
    assert_eq!((first.call(&Call::Status), starts.load(Ordering::SeqCst)), (failed, 2));
    Ok(())
}

const PULSING: &[u8] = b"GET /v1/pulse HTTP/1.1\r\nHost: x\r\n\r\n";
const UNTRUSTED_PULSING: &[u8] = b"GET /v1/pulse HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer wrong\r\n\r\n";
const POSTED_PULSE: &[u8] = b"POST /v1/pulse HTTP/1.1\r\nHost: x\r\nContent-Length: 0\r\n\r\n";

#[test]
fn every_door_answers_its_pulse_at_once_and_before_any_token_is_looked_at() -> Tested {
    let hosted = Hosted::doored()?;
    for address in [hosted.address.clone(), hosted.network()?] {
        for asked in [PULSING, UNTRUSTED_PULSING] {
            let shown = answer(&talked(&address, asked)?);
            assert_eq!((shown.status, shown.body), (200, Vec::new()), "{address}");
        }
        assert_eq!(answer(&talked(&address, POSTED_PULSE)?).status, 401, "{address}");
    }
    Ok(())
}

#[test]
fn a_door_that_speaks_tls_answers_its_pulse_over_it() -> Tested {
    let door = secured(&papers(1, HOST))?;
    let trusted = Trusted::read(papers(1, HOST).certificate.as_bytes(), &door.certificate)?;
    let asked = Outgoing { address: &door.listen, host: &door.listen, path: "/v1/pulse", headers: &[], posted: None };
    let patience = Patience { reach: REACH, greeting: REACH, answer: REACH };
    let answered = responded(&Dialer::default(), &asked, patience, &|_peer| Ok(Some(trusted.clone())))
        .map_err(|unanswered| format!("{unanswered:?}"))?;
    assert_eq!(answered.status(), 200);
    assert_eq!(answered.whole(0).map_err(|unanswered| format!("{unanswered:?}"))?, Vec::<u8>::new());
    let plain = answer(&talked(&door.listen, PULSING)?);
    assert_eq!((plain.status, at(&json(&plain.body)?, "/error").as_str()), (400, TLS_ONLY));
    Ok(())
}
