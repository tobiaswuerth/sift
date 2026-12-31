use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};
use std::sync::Arc;
use std::time::Duration;

use sift_core::secret::same;
use sift_engine::access::Granted;
use sift_engine::config::{Config, Secret};
use sift_engine::door::{self, Door};
use sift_engine::engine::{Engine, call_with};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::Reply;
use sift_engine::secret::fresh;
use sift_engine::tokens;
use sift_reach::dial::Dialer;

use crate::arrivals::Opening;
pub use crate::http::connection::DoorWaits;
use crate::http::connection::Reception;
use crate::http::door::{Listening, tcp_opening};
use crate::http::exchange::{
    Answered, CALL_PATH, Handler, HttpStatus, Inbound, MISSING_TOKEN, UNCHECKED_TOKEN, Verifier, refused,
};
use crate::identity::Renewal;
use crate::wire::{replies, requests};

const LISTEN_LOOKUP: Duration = Duration::from_secs(5);
const LOOPBACK: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);

pub struct Host {
    home: Home,
    door: Door,
    network: Option<SocketAddr>,
    renewal: Option<Renewal>,
    listening: Listening,
}

struct Bound {
    listener: TcpListener,
    place: SocketAddr,
}

fn unopened(address: &str, error: &io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{address} cannot be opened: {error}"))
}

fn bound(address: &str, places: &[SocketAddr]) -> io::Result<Bound> {
    let opened = TcpListener::bind(places).and_then(|listener| {
        let place = listener.local_addr()?;
        Ok(Bound { listener, place })
    });
    opened.map_err(|error| unopened(address, &error))
}

struct NetworkDoor {
    address: String,
    dialer: Dialer,
    renewal: Option<Renewal>,
}

#[derive(Default)]
struct Outward {
    place: Option<SocketAddr>,
    renewal: Option<Renewal>,
}

const REOPENED: &str = "until that is mended no engine starts; `sift door --off` closes the network door";

fn network_door(home: &Home, config: &Config) -> Result<Option<NetworkDoor>, Fault> {
    let Some(address) = &config.listen else { return Ok(None) };
    let dialer = Dialer::timed(Arc::clone(&home.clock));
    Ok(Some(NetworkDoor { address: address.clone(), dialer, renewal: Renewal::begin(home, config)? }))
}

fn plain(address: &str) -> Fault {
    Fault::Refused(format!(
        "`door.listen` is `{address}`, an address other machines reach, and a door on a network speaks TLS: give it \
         a certificate and its key with `sift door {address} --certificate FILE --key FILE`, or listen on 127.0.0.1"
    ))
}

fn loopback_guard(token: Secret) -> Verifier {
    Arc::new(move |given: &str| {
        if same(given, token.as_str()) {
            Ok(Granted::Everything)
        } else {
            Err(refused(HttpStatus::Unauthorized, MISSING_TOKEN))
        }
    })
}

fn named_guard(engine: &Arc<Engine>) -> Verifier {
    let engine = Arc::clone(engine);
    Arc::new(move |given: &str| match tokens::verified(engine.home(), given) {
        Ok(Some(reach)) => Ok(reach),
        Ok(None) => Err(refused(HttpStatus::Unauthorized, MISSING_TOKEN)),
        Err(_unreadable) => Err(refused(HttpStatus::Unavailable, UNCHECKED_TOKEN)),
    })
}

pub struct Given {
    pub opening: Opening,
    pub place: SocketAddr,
    pub waits: DoorWaits,
}

impl Given {
    pub fn loopback() -> io::Result<Self> {
        let local = bound(&LOOPBACK.to_string(), &[LOOPBACK])?;
        Ok(Self { opening: tcp_opening(local.listener), place: local.place, waits: DoorWaits::default() })
    }
}

impl NetworkDoor {
    fn places(&self) -> io::Result<Vec<SocketAddr>> {
        self.dialer.places(&self.address, LISTEN_LOOKUP).map_err(|error| unopened(&self.address, &error))
    }

    fn require_tls_at(&self, places: &[SocketAddr]) -> Result<(), Fault> {
        let outward = places.iter().any(|place| !place.ip().is_loopback());
        if outward && self.renewal.is_none() { Err(plain(&self.address)) } else { Ok(()) }
    }
}

pub fn check(home: &Home, config: &Config) -> Result<(), Fault> {
    let Some(network) = network_door(home, config)? else { return Ok(()) };
    network.places().map_or(Ok(()), |places| network.require_tls_at(&places))
}

fn networked(listening: &mut Listening, reception: Reception, network: NetworkDoor) -> Result<Outward, Fault> {
    let places = network.places().map_err(Fault::failed)?;
    network.require_tls_at(&places)?;
    let door = bound(&network.address, &places).map_err(Fault::failed)?;
    let presented = network.renewal.as_ref().map(Renewal::presented);
    listening.serve(tcp_opening(door.listener), Reception { presented, ..reception }).map_err(Fault::failed)?;
    Ok(Outward { place: Some(door.place), renewal: network.renewal })
}

fn hosted(engine: &Arc<Engine>, given: Given, network: Option<NetworkDoor>) -> Result<Host, Fault> {
    let clock = Arc::clone(&engine.home().clock);
    let mut listening = Listening::begin(clock, given.waits).map_err(Fault::failed)?;
    let mark = Some(fresh()?);
    let door = Door { address: given.place.to_string(), token: Secret::new(fresh()?), mark: mark.clone() };
    let handler = handler(engine, door.clone());
    let guard = loopback_guard(door.token.clone());
    let local = Reception { handler: Arc::clone(&handler), guard, presented: None, mark };
    listening.serve(given.opening, local).map_err(Fault::failed)?;
    let named = Reception { handler, guard: named_guard(engine), presented: None, mark: None };
    let opened = network.map(|network| networked(&mut listening, named, network)).transpose();
    let opened = opened.map_err(|fault| fault.advised(REOPENED))?.unwrap_or_default();
    Ok(Host { home: engine.home().clone(), door, network: opened.place, renewal: opened.renewal, listening })
}

impl Host {
    pub fn open(engine: &Arc<Engine>) -> Result<Self, Fault> {
        Self::open_given(engine, Given::loopback().map_err(Fault::failed)?)
    }

    pub fn open_given(engine: &Arc<Engine>, given: Given) -> Result<Self, Fault> {
        let network = network_door(engine.home(), &engine.config()).map_err(|fault| fault.advised(REOPENED))?;
        let host = hosted(engine, given, network)?;
        door::announce(&host.home, &host.door)?;
        Ok(host)
    }

    #[must_use]
    pub const fn network(&self) -> Option<SocketAddr> {
        self.network
    }

    pub const fn renewal(&mut self) -> Option<Renewal> {
        self.renewal.take()
    }

    pub fn serve_until(&mut self, ended: &mut dyn FnMut(Doors) -> bool) -> Result<(), Fault> {
        loop {
            while !ended(Doors::Open) {}
            self.listening.pause().map_err(Fault::failed)?;
            if ended(Doors::Paused) {
                return Ok(());
            }
            self.listening.resume();
        }
    }

    pub fn close(mut self) -> Result<(), Fault> {
        let withdrawn = door::withdraw(&self.home, &self.door);
        let closed = self.listening.close().map_err(Fault::failed);
        withdrawn.and(closed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doors {
    Open,
    Paused,
}

impl Drop for Host {
    fn drop(&mut self) {
        door::withdraw(&self.home, &self.door).ok();
        self.listening.close().ok();
    }
}

fn handler(engine: &Arc<Engine>, door: Door) -> Handler {
    let engine = Arc::clone(engine);
    Arc::new(move |asked: &Inbound| -> Answered {
        let Some(name) = asked.path.strip_prefix(CALL_PATH) else {
            return refused(
                HttpStatus::NotFound,
                "the calls live under /v1/: search, read, collections, sync, load, status, stop",
            );
        };
        let decoded = requests::decoded(name, &asked.body);
        let called = decoded.and_then(|call| requests::answering(call, asked.answer.as_deref()));
        let answered = called.and_then(|call| {
            let reply = call_with(engine.as_ref(), &call, &asked.reach, &asked.asker)?;
            if matches!(reply, Reply::Stopping { .. }) {
                door::withdraw(engine.home(), &door)?;
            }
            Ok(reply)
        });
        match answered {
            Ok(reply) => Answered { status: HttpStatus::Ok, body: replies::encoded(&reply) },
            Err(fault) => faulted(&fault),
        }
    })
}

fn faulted(fault: &Fault) -> Answered {
    let status = match fault {
        Fault::Misasked(_) | Fault::Refused(_) => HttpStatus::BadRequest,
        Fault::Failed(_) | Fault::Unreachable(_) => HttpStatus::Failed,
    };
    refused(status, &fault.to_string())
}
