use std::future;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sift_engine::door::DOOR;
use sift_engine::fault::Fault;
use sift_serve::arrivals::{Arrivals, Arriving, Opening};
use sift_serve::host::{Given, Host};
use sift_testkit::wire::request;

use crate::rig::{Rig, Tested, door_of};

const PAUSE: Duration = Duration::from_millis(25);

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
    let host = Host::open_given(&engine, Given { opening, place, pause: PAUSE })?;
    let (address, token) = door_of(&rig.home)?;
    assert_eq!(address, place.to_string());
    assert_eq!(request(&address, "/v1/status", Some(&token), "{}")?.status, 200);
    assert_eq!(rig.home.clock.now().since(started), PAUSE);
    host.close()?;
    Ok(())
}

#[test]
fn a_door_that_cannot_open_its_acceptor_does_not_open_and_leaves_no_door_file() -> Tested {
    let rig = Rig::seeded()?;
    let engine = rig.engine()?;
    let place = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
    let opening: Opening = Box::new(|| Err(io::Error::other("the acceptor could not be opened")));
    let opened = Host::open_given(&engine, Given { opening, place, pause: Duration::ZERO });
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
