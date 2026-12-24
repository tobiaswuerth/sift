use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_reach::dial::Dialer;
use sift_reach::network::Network;
use sift_testkit::clock::{Still, until};
use sift_testkit::latch::Latch;

type Tested = Result<(), Box<dyn std::error::Error>>;

const NAMED: &str = "notes.example.org:443";
const OTHER: &str = "models.example.org:443";
const NOWHERE: &str = "nowhere.example.org:443";
const HELD: Duration = Duration::from_secs(8);
const HURRIED: Duration = Duration::from_millis(10);
const CALLS: usize = 6;

#[derive(Default)]
struct Hanging {
    latch: Latch,
    asked: Mutex<Vec<String>>,
}

impl Network for Hanging {
    fn places(&self, address: &str) -> io::Result<Vec<SocketAddr>> {
        let mut asked = locked(&self.asked);
        asked.push(address.to_owned());
        let port = u16::try_from(asked.len()).map_err(io::Error::other)?;
        drop(asked);
        self.latch.closed_after(HELD);
        if address == NOWHERE {
            return Err(io::Error::new(io::ErrorKind::HostUnreachable, "no such name"));
        }
        Ok(vec![SocketAddr::from((Ipv4Addr::LOCALHOST, port))])
    }

    fn connect(&self, place: &SocketAddr, _most: Duration) -> io::Result<TcpStream> {
        Err(io::Error::other(format!("lookup {} was dialed", place.port())))
    }
}

struct Hung {
    network: Arc<Hanging>,
    dialer: Dialer,
}

fn hung() -> Hung {
    let network = Arc::new(Hanging::default());
    let dialer = Dialer::new(Arc::<Hanging>::clone(&network), Arc::new(Still::default()));
    Hung { network, dialer }
}

impl Hung {
    fn said(&self, address: &str, most: Duration) -> Option<String> {
        self.dialer.connected(address, most).err().map(|error| error.to_string())
    }

    fn asked(&self) -> Vec<String> {
        locked(&self.network.asked).clone()
    }
}

#[test]
fn while_the_lookup_of_a_name_hangs_further_calls_begin_no_other_for_it() {
    let hung = hung();
    for _ in 0..CALLS {
        assert_eq!(hung.said(NAMED, HURRIED).as_deref(), Some("the name was not looked up within 10 ms"));
    }
    assert_eq!(hung.said(OTHER, HURRIED).as_deref(), Some("the name was not looked up within 10 ms"));
    until(|| hung.asked().iter().any(|name| name == OTHER));
    hung.network.latch.release();
    let mut asked = hung.asked();
    asked.sort_unstable();
    assert_eq!(asked, [OTHER, NAMED]);
}

#[test]
fn a_lookup_that_others_gave_up_on_still_answers_who_waits_and_the_next_call_looks_anew() -> Tested {
    let hung = Arc::new(hung());
    let patient = Arc::clone(&hung);
    let waiting = std::thread::spawn(move || patient.said(NAMED, HELD));
    until(|| hung.asked().len() == 1);
    assert_eq!(hung.said(NAMED, HURRIED).as_deref(), Some("the name was not looked up within 10 ms"));
    hung.network.latch.release();
    let answered = waiting.join().map_err(|_broke| "the patient call broke off")?;
    assert_eq!(answered.as_deref(), Some("lookup 1 was dialed"));
    assert_eq!(hung.said(NAMED, HELD).as_deref(), Some("lookup 2 was dialed"));
    assert_eq!(hung.asked(), [NAMED, NAMED]);
    Ok(())
}

#[test]
fn a_name_that_cannot_be_looked_up_is_refused_with_the_systems_kind_and_reason() {
    let hung = hung();
    hung.network.latch.release();
    let refused = hung.dialer.connected(NOWHERE, HELD).err().map(|error| (error.kind(), error.to_string()));
    assert_eq!(refused, Some((io::ErrorKind::HostUnreachable, "no such name".to_owned())));
}

#[test]
fn a_name_is_looked_up_with_the_resolver_of_the_system() -> Tested {
    let places = Dialer::default().places("localhost:7420", HELD)?;
    assert!(places.contains(&SocketAddr::from((Ipv4Addr::LOCALHOST, 7420))), "{places:?}");
    Ok(())
}
