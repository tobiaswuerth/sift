use std::future;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sift_core::time::{Clock, Moment};
use sift_engine::call::Call;
use sift_engine::config::{Origin, Remote};
use sift_engine::door::DOOR;
use sift_engine::engine::Engine;
use sift_engine::far::Far;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::Reply;
use sift_serve::arrivals::{Arrivals, Arriving, Opening};
use sift_serve::host::{DoorWaits, Given, Host};
use sift_testkit::clock::{Still, until};
use sift_testkit::latch::Latch;
use sift_testkit::wire::request;

use crate::far::remote;
use crate::raw::{answer, head};
use crate::rig::{Rig, Tested, at, door_of, far, json, options};

const PAUSE: Duration = Duration::from_millis(25);
pub(crate) const PATIENCE: Duration = Duration::from_secs(5);
const HOLD: Duration = Duration::from_secs(30);

struct FailsOnce {
    failed: AtomicBool,
    taken: AtomicBool,
    listener: TcpListener,
}

impl Arrivals for FailsOnce {
    fn arrive(&self) -> Arriving<'_> {
        Box::pin(async move {
            if !self.failed.swap(true, Ordering::SeqCst) {
                return Err(io::Error::other("the machine is out of handles"));
            }
            if self.taken.swap(true, Ordering::SeqCst) {
                return future::pending().await;
            }
            self.listener.accept().map(|(stream, _)| stream)
        })
    }
}

#[test]
fn a_door_whose_accept_fails_pauses_and_goes_on_serving() -> Tested {
    let rig = Rig::seeded()?;
    let engine = rig.engine()?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let place = listener.local_addr()?;
    let arrivals: Box<dyn Arrivals> =
        Box::new(FailsOnce { failed: AtomicBool::new(false), taken: AtomicBool::new(false), listener });
    let opening: Opening = Box::new(move || Ok(arrivals));
    let started = rig.home.clock.now();
    let host =
        Host::open_given(&engine, Given { opening, place, waits: DoorWaits { pause: PAUSE, ..DoorWaits::default() } })?;
    let (address, token) = door_of(&rig.home)?;
    assert_eq!(address, place.to_string());
    assert_eq!(request(&address, "/v1/status", Some(&token), "{}")?.status, 200);
    assert_eq!(rig.home.clock.now().since(started), PAUSE);
    host.close()?;
    Ok(())
}

struct GivesOne {
    given: AtomicBool,
    listener: TcpListener,
}

impl Arrivals for GivesOne {
    fn arrive(&self) -> Arriving<'_> {
        let given = self.given.swap(true, Ordering::SeqCst);
        let arrived = if given { Err(io::Error::other("out of handles")) } else { self.listener.accept() };
        Box::pin(future::ready(arrived.map(|(stream, _)| stream)))
    }
}

#[derive(Default)]
struct Resting {
    still: Still,
    released: Latch,
}

impl Clock for Resting {
    fn now(&self) -> Moment {
        self.still.now()
    }

    fn rest(&self, _: Duration) {
        assert!(!self.released.closed_after(HOLD), "the rest was never ended");
    }
}

#[test]
fn a_caller_is_answered_while_the_door_rests_after_a_failed_accept() -> Tested {
    let rig = Rig::seeded()?;
    let resting = Arc::new(Resting::default());
    let clock: Arc<dyn Clock> = Arc::<Resting>::clone(&resting);
    let engine = Arc::new(Engine::open(Home { clock, ..rig.home.clone() }, options(), Arc::new(far()))?);
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let place = listener.local_addr()?;
    let arrivals: Box<dyn Arrivals> = Box::new(GivesOne { given: AtomicBool::new(false), listener });
    let host = Host::open_given(
        &engine,
        Given { opening: Box::new(move || Ok(arrivals)), place, waits: DoorWaits::default() },
    )?;
    let (address, token) = door_of(&rig.home)?;
    let answered = request(&address, "/v1/collections", Some(&token), "{}").map(|response| response.status);
    resting.released.release();
    assert_eq!(answered.map_err(|error| error.kind()), Ok(200));
    host.close()?;
    Ok(())
}

#[test]
fn a_door_that_cannot_open_its_acceptor_does_not_open_and_leaves_no_door_file() -> Tested {
    let rig = Rig::seeded()?;
    let engine = rig.engine()?;
    let place = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
    let opening: Opening = Box::new(|| Err(io::Error::other("the acceptor could not be opened")));
    let opened = Host::open_given(&engine, Given { opening, place, waits: DoorWaits::default() });
    assert_eq!(opened.err().map(|fault| fault.to_string()), Some("the acceptor could not be opened".to_owned()));
    assert_eq!(rig.home.get(DOOR)?, None);
    Ok(())
}

#[test]
fn a_closed_host_withdraws_its_door_file() -> Tested {
    let rig = Rig::seeded()?;
    let engine = rig.engine()?;
    let host = Host::open(&engine)?;
    let (address, _) = door_of(&rig.home)?;
    assert_eq!(address.parse::<SocketAddr>().map(|place| place.ip()), Ok(IpAddr::V4(Ipv4Addr::LOCALHOST)));
    host.close()?;
    assert_eq!(rig.home.get(DOOR)?, None);
    Ok(())
}

#[test]
fn a_close_whose_door_cannot_be_withdrawn_returns_that_fault() -> Tested {
    let rig = Rig::seeded()?;
    let engine = rig.engine()?;
    let host = Host::open(&engine)?;
    rig.files.faults.refuse_at(rig.files.faults.changes());
    let place = rig.home.folder.join("door.json");
    let wanted = Err(Fault::Refused(format!("{}: the fake files refused this write", place.display())));
    assert_eq!(host.close(), wanted);
    assert_eq!(rig.home.get(DOOR)?, None);
    Ok(())
}

struct Held {
    entered: Arc<Latch>,
    released: Arc<Latch>,
}

impl Far for Held {
    fn call(&self, _: &Remote, _: &Call, _: Duration) -> Result<Reply, Fault> {
        self.entered.release();
        if self.released.closed_after(HOLD) {
            return Err(Fault::Failed("the handler was never released".to_owned()));
        }
        Err(Fault::Failed("the handler was released".to_owned()))
    }
}

pub(crate) struct Stuck {
    pub(crate) rig: Rig,
    pub(crate) engine: Arc<Engine>,
    pub(crate) entered: Arc<Latch>,
    pub(crate) released: Arc<Latch>,
}

pub(crate) fn far_rig() -> Result<Rig, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let mut config = rig.notes()?;
    config.collections.insert("far".to_owned(), Origin::Remote(remote("127.0.0.1:1", "t")));
    rig.home.write(&config)?;
    Ok(rig)
}

impl Stuck {
    pub(crate) fn begin() -> Result<Self, Box<dyn std::error::Error>> {
        let rig = far_rig()?;
        let entered = Arc::new(Latch::default());
        let released = Arc::new(Latch::default());
        let far: Arc<dyn Far> = Arc::new(Held { entered: Arc::clone(&entered), released: Arc::clone(&released) });
        let engine = rig.engine_with(far)?;
        Ok(Self { rig, engine, entered, released })
    }
}

#[test]
fn a_request_in_flight_when_the_door_closes_is_answered_in_full() -> Tested {
    let Stuck { rig, engine, entered, released } = Stuck::begin()?;
    let host = Host::open(&engine)?;
    let (address, token) = door_of(&rig.home)?;
    let body = "{\"pointers\":\"far/a.md\"}";
    let fields = format!("Content-Length: {}\r\n", body.len());
    let sent = format!("{}{body}", head("POST /v1/read HTTP/1.1", &token, &fields));
    let mut stream = TcpStream::connect(&address)?;
    stream.write_all(sent.as_bytes())?;
    assert!(!entered.closed_after(PATIENCE), "the handler was not reached");
    let closing = std::thread::spawn(move || host.close());
    until(|| matches!(TcpStream::connect(&address), Err(error) if error.kind() == io::ErrorKind::ConnectionRefused));
    released.release();
    let closed = closing.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
    closed?;
    stream.set_read_timeout(Some(PATIENCE))?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw)?;
    let answered = answer(&raw);
    assert_eq!(answered.status, 200);
    let parsed = json(&answered.body)?;
    assert_eq!(at(&parsed, "/failed/0/reason"), "the handler was released");
    Ok(())
}

#[test]
fn a_door_cuts_a_silent_caller_off_after_five_seconds_and_one_that_takes_nothing_after_twenty() {
    let waits = DoorWaits::default();
    assert_eq!([waits.greeting, waits.asking, waits.drain], [Duration::from_secs(5); 3]);
    assert_eq!([waits.pause, waits.taking], [Duration::from_millis(100), Duration::from_secs(20)]);
}
