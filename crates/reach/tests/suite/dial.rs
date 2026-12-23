use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::Clock;
use sift_reach::dial::Dialer;
use sift_reach::network::Network;
use sift_testkit::clock::Still;
use sift_testkit::latch::Latch;

type Tested = Result<(), Box<dyn std::error::Error>>;

const NAMED: &str = "models.example.org:443";
const MOST: Duration = Duration::from_secs(10);
const HELD: Duration = Duration::from_secs(8);

#[derive(Default)]
struct Roads {
    places: Vec<SocketAddr>,
    open: Option<SocketAddr>,
    looking: Duration,
    trying: Duration,
    clock: Arc<Still>,
    tried: Mutex<Vec<(u16, Duration)>>,
}

impl Network for Roads {
    fn places(&self, address: &str) -> io::Result<Vec<SocketAddr>> {
        self.clock.advance(self.looking);
        if address == NAMED { Ok(self.places.clone()) } else { Err(io::Error::other(format!("asked for {address}"))) }
    }

    fn connect(&self, place: &SocketAddr, most: Duration) -> io::Result<TcpStream> {
        locked(&self.tried).push((place.port(), most));
        if self.open == Some(*place) {
            return TcpStream::connect(place);
        }
        self.clock.advance(self.trying.min(most));
        Err(io::Error::new(io::ErrorKind::ConnectionRefused, format!("{} is closed", place.port())))
    }
}

fn places(ports: &[u16]) -> Vec<SocketAddr> {
    ports.iter().map(|port| SocketAddr::from((Ipv4Addr::LOCALHOST, *port))).collect()
}

fn dialed(roads: Roads, address: &str) -> (io::Result<TcpStream>, Vec<(u16, Duration)>) {
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&roads.clock);
    let roads = Arc::new(roads);
    let reached = Dialer::new(Arc::<Roads>::clone(&roads), clock).connected(address, MOST);
    let tried = locked(&roads.tried).clone();
    (reached, tried)
}

fn said(reached: io::Result<TcpStream>) -> Option<(io::ErrorKind, String)> {
    reached.err().map(|error| (error.kind(), error.to_string()))
}

#[test]
fn the_time_of_the_lookup_is_taken_from_the_one_deadline_that_all_addresses_share() {
    let slow = Duration::from_secs(20);
    let roads = Roads { places: places(&[1, 2, 3]), looking: Duration::from_secs(4), trying: slow, ..Roads::default() };
    let (reached, tried) = dialed(roads, NAMED);
    let two = Duration::from_secs(2);
    assert_eq!(tried, [(1, two), (2, two), (3, two)]);
    assert_eq!(said(reached), Some((io::ErrorKind::ConnectionRefused, "3 is closed".to_owned())));
}

#[test]
fn an_address_that_fails_at_once_leaves_its_time_to_the_next() {
    let roads = Roads { places: places(&[1, 2]), ..Roads::default() };
    let (reached, tried) = dialed(roads, NAMED);
    assert_eq!(tried, [(1, Duration::from_secs(5)), (2, MOST)]);
    assert_eq!(said(reached), Some((io::ErrorKind::ConnectionRefused, "2 is closed".to_owned())));
}

#[test]
fn a_lookup_that_used_up_the_deadline_leaves_no_address_to_try() {
    let roads = Roads { places: places(&[1]), looking: MOST, ..Roads::default() };
    let (reached, tried) = dialed(roads, NAMED);
    assert_eq!(tried, []);
    let told = "no address of it answered within 10 s".to_owned();
    assert_eq!(said(reached), Some((io::ErrorKind::TimedOut, told)));
}

#[test]
fn an_address_is_given_a_millisecond_when_less_of_the_deadline_is_left() {
    let moment = Duration::from_nanos(1);
    let roads = Roads { places: places(&[1, 2]), looking: MOST.saturating_sub(moment), ..Roads::default() };
    let (_reached, tried) = dialed(roads, NAMED);
    let least = Duration::from_millis(1);
    assert_eq!(tried, [(1, least), (2, least)]);
}

#[test]
fn the_first_address_that_answers_is_taken_and_no_other_is_tried() -> Tested {
    let listening = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let open = listening.local_addr()?;
    let roads =
        Roads { places: [places(&[1]), vec![open], places(&[3])].concat(), open: Some(open), ..Roads::default() };
    let (reached, tried) = dialed(roads, NAMED);
    assert_eq!(reached?.peer_addr()?, open);
    let ports: Vec<u16> = tried.iter().map(|(port, _)| *port).collect();
    assert_eq!(ports, [1, open.port()]);
    Ok(())
}

#[test]
fn an_address_in_figures_is_dialed_without_a_lookup_and_a_name_without_places_is_refused() {
    let (reached, tried) = dialed(Roads::default(), "127.0.0.1:7");
    assert_eq!(tried, [(7, MOST)]);
    assert_eq!(said(reached), Some((io::ErrorKind::ConnectionRefused, "7 is closed".to_owned())));
    let (nowhere, untried) = dialed(Roads::default(), NAMED);
    assert_eq!(untried, []);
    assert_eq!(said(nowhere), Some((io::ErrorKind::NotFound, "the name leads to no address".to_owned())));
}

struct Mute {
    latch: Arc<Latch>,
}

impl Network for Mute {
    fn places(&self, _address: &str) -> io::Result<Vec<SocketAddr>> {
        self.latch.closed_after(HELD);
        Ok(places(&[1]))
    }

    fn connect(&self, _place: &SocketAddr, _most: Duration) -> io::Result<TcpStream> {
        Err(io::Error::other("dialed"))
    }
}

#[test]
fn a_lookup_that_does_not_come_back_is_given_up_after_the_deadline() {
    let latch = Arc::new(Latch::default());
    let dialer = Dialer::new(Arc::new(Mute { latch: Arc::clone(&latch) }), Arc::new(Still::default()));
    let reached = dialer.connected(NAMED, Duration::from_millis(30));
    latch.release();
    let told = "the name was not looked up within 30 ms".to_owned();
    assert_eq!(said(reached), Some((io::ErrorKind::TimedOut, told)));
}
