use std::collections::BTreeSet;
use std::hint::spin_loop;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::panic::resume_unwind;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use sift_core::held::locked;
use sift_reach::dial::Dialer;
use sift_reach::network::Network;
use sift_testkit::clock::{Still, until};
use sift_testkit::latch::Latch;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

const MOST: usize = 64;
const HELD: Duration = Duration::from_secs(8);
const PATIENT: Duration = Duration::from_secs(4);
const NAMED: &str = "notes.example.org:443";
const DIALED: &str = "the place was dialed";
const LATE: &str = "the name was not looked up within 0 ms";
const CROWDED: &str = "64 other names are still being looked up: try again when some have been answered, and check this machine's name service if this stays";
const BROKE: &str =
    "the name was not looked up, as the work broke off: the resolver gave way: try again, and report it if this stays";
const GAVE_WAY: &str = "the resolver gave way";

const CALLERS: usize = 96;
const ROUNDS: usize = 40;
const SHARED_NAMES: u64 = 80;
const MOST_SPINS: u64 = 640;
const BREAKS_EVERY: usize = 5;

fn name(number: usize) -> String {
    format!("host-{number}.example.org:443")
}

fn dialer(network: Arc<dyn Network>) -> Dialer {
    Dialer::new(network, Arc::new(Still::default()))
}

fn said(dialer: &Dialer, address: &str, most: Duration) -> String {
    dialer.connected(address, most).map_or_else(|error| error.to_string(), |_stream| "connected".to_owned())
}

fn dialed() -> io::Result<TcpStream> {
    Err(io::Error::other(DIALED))
}

fn somewhere() -> Vec<SocketAddr> {
    vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 443))]
}

fn await_underway<N>(network: &Arc<N>, lookups: usize) {
    let held_by_the_test_and_its_dialer = 2;
    until(|| Arc::strong_count(network) == lookups.saturating_add(held_by_the_test_and_its_dialer));
}

#[derive(Default)]
struct Hanging {
    first: Latch,
    others: Latch,
}

impl Network for Hanging {
    fn places(&self, address: &str) -> io::Result<Vec<SocketAddr>> {
        let latch = if address == name(0) { &self.first } else { &self.others };
        latch.closed_after(HELD);
        Ok(somewhere())
    }

    fn connect(&self, _place: &SocketAddr, _most: Duration) -> io::Result<TcpStream> {
        dialed()
    }
}

#[test]
fn a_name_beyond_the_most_looked_up_at_once_is_refused_until_one_of_them_returns() {
    let network = Arc::new(Hanging::default());
    let dialer = dialer(Arc::<Hanging>::clone(&network));
    for number in 0..MOST {
        assert_eq!(said(&dialer, &name(number), Duration::ZERO), LATE, "{number}");
    }
    let refused = dialer.connected(&name(MOST), Duration::ZERO).err().map(|error| (error.kind(), error.to_string()));
    assert_eq!(refused, Some((io::ErrorKind::ResourceBusy, CROWDED.to_owned())));
    assert_eq!(said(&dialer, &name(1), Duration::ZERO), LATE, "a lookup underway is still shared");
    network.first.release();
    await_underway(&network, MOST - 1);
    assert_eq!(said(&dialer, &name(MOST), Duration::ZERO), LATE, "the place that came free is taken");
    assert_eq!(said(&dialer, &name(0), Duration::ZERO), CROWDED);
    network.others.release();
    await_underway(&network, 0);
    assert_eq!(said(&dialer, &name(0), PATIENT), DIALED);
    await_underway(&network, 0);
}

#[derive(Default)]
struct Breaking {
    asked: AtomicUsize,
}

impl Network for Breaking {
    fn places(&self, _address: &str) -> io::Result<Vec<SocketAddr>> {
        if self.asked.fetch_add(1, Ordering::SeqCst) == 0 {
            resume_unwind(Box::new(GAVE_WAY));
        }
        Ok(somewhere())
    }

    fn connect(&self, _place: &SocketAddr, _most: Duration) -> io::Result<TcpStream> {
        dialed()
    }
}

#[test]
fn a_lookup_that_breaks_off_is_told_to_who_waits_and_the_next_call_looks_anew() {
    let network = Arc::new(Breaking::default());
    let dialer = dialer(Arc::<Breaking>::clone(&network));
    let answers = [said(&dialer, NAMED, PATIENT), said(&dialer, NAMED, PATIENT)];
    assert_eq!(answers, [BROKE, DIALED]);
    await_underway(&network, 0);
}

#[derive(Default)]
struct Crowd {
    gate: Latch,
    underway: Mutex<BTreeSet<String>>,
    most: AtomicUsize,
    twice: AtomicUsize,
    asked: AtomicUsize,
    refused: AtomicUsize,
}

impl Network for Crowd {
    fn places(&self, address: &str) -> io::Result<Vec<SocketAddr>> {
        let mut underway = locked(&self.underway);
        let fresh = underway.insert(address.to_owned());
        self.most.fetch_max(underway.len(), Ordering::SeqCst);
        drop(underway);
        self.twice.fetch_add(usize::from(!fresh), Ordering::SeqCst);
        let number = self.asked.fetch_add(1, Ordering::SeqCst);
        self.gate.closed_after(HELD);
        (0..MOST_SPINS).for_each(|_| spin_loop());
        locked(&self.underway).remove(address);
        if number.is_multiple_of(BREAKS_EVERY) {
            resume_unwind(Box::new(GAVE_WAY));
        }
        Ok(somewhere())
    }

    fn connect(&self, _place: &SocketAddr, _most: Duration) -> io::Result<TcpStream> {
        dialed()
    }
}

fn call(network: &Crowd, dialer: &Dialer, caller: usize) -> Vec<String> {
    let first = said(dialer, &name(caller), HELD);
    network.refused.fetch_add(usize::from(first == CROWDED), Ordering::SeqCst);
    let mut seeded = Seeded::new(u64::try_from(caller).unwrap_or_default());
    let mut answers = vec![first];
    for _ in 0..ROUNDS {
        let address = format!("shared-{}.example.org:443", seeded.below(SHARED_NAMES));
        answers.push(said(dialer, &address, HELD));
        (0..seeded.below(MOST_SPINS)).for_each(|_| spin_loop());
    }
    answers
}

#[test]
fn callers_at_once_are_each_answered_or_refused_and_never_more_than_the_most_are_looked_up() -> Tested {
    let network = Arc::new(Crowd::default());
    let dialer = dialer(Arc::<Crowd>::clone(&network));
    let answers = thread::scope(|scope| -> io::Result<Vec<String>> {
        let (network, dialer) = (network.as_ref(), &dialer);
        let start = |caller| thread::Builder::new().spawn_scoped(scope, move || call(network, dialer, caller));
        let calling = (0..CALLERS).map(start).collect::<io::Result<Vec<_>>>()?;
        until(|| network.asked.load(Ordering::SeqCst) + network.refused.load(Ordering::SeqCst) >= CALLERS);
        network.gate.release();
        let ended = calling.into_iter().map(|caller| caller.join().unwrap_or_else(|panic| resume_unwind(panic)));
        Ok(ended.flatten().collect())
    })?;
    await_underway(&network, 0);
    let foreseen = [DIALED, CROWDED, BROKE];
    let others: Vec<&String> = answers.iter().filter(|said| !foreseen.contains(&said.as_str())).collect();
    assert_eq!(others, Vec::<&String>::new());
    assert_eq!(answers.len(), CALLERS * (ROUNDS + 1));
    let counted = [&network.most, &network.twice, &network.refused].map(|count| count.load(Ordering::SeqCst));
    assert_eq!(counted, [MOST, 0, CALLERS - MOST]);
    Ok(())
}
