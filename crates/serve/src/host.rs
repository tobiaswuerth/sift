use std::io;
use std::net::{SocketAddr, TcpListener};
use std::sync::Arc;
use std::time::Duration;

use sift_core::secret::same;
use sift_engine::access::Granted;
use sift_engine::config::{Config, Secret};
use sift_engine::door::{self, Door};
use sift_engine::engine::{Engine, call_with};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::secret::fresh;
use sift_engine::tokens;

use crate::arrivals::Opening;
use crate::http::door::{ACCEPT_PAUSE, Listening, tcp_opening};
use crate::http::exchange::{
    Answered, Handler, HttpStatus, Inbound, MISSING_TOKEN, UNCHECKED_TOKEN, Verifier, refused,
};
use crate::wire::{replies, requests};

const LOOPBACK: &str = "127.0.0.1:0";

pub struct Host {
    home: Home,
    door: Door,
    network: Option<SocketAddr>,
    listening: Listening,
}

struct Bound {
    listener: TcpListener,
    place: SocketAddr,
}

fn unopened(address: &str, error: &io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{address} cannot be opened: {error}"))
}

fn bound(address: &str) -> io::Result<Bound> {
    let opened = TcpListener::bind(address).and_then(|listener| {
        let place = listener.local_addr()?;
        Ok(Bound { listener, place })
    });
    opened.map_err(|error| unopened(address, &error))
}

struct NetworkDoor {
    address: String,
}

fn network_door(config: &Config) -> Option<NetworkDoor> {
    config.listen.as_ref().map(|address| NetworkDoor { address: address.clone() })
}

fn loopback_guard(token: String) -> Verifier {
    Arc::new(move |given: &str| {
        if same(given, &token) {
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
    pub pause: Duration,
}

impl Given {
    pub fn loopback() -> io::Result<Self> {
        let local = bound(LOOPBACK)?;
        Ok(Self { opening: tcp_opening(local.listener), place: local.place, pause: ACCEPT_PAUSE })
    }
}

fn hosted(engine: &Arc<Engine>, token: String, given: Given, network: Option<&NetworkDoor>) -> io::Result<Host> {
    let clock = Arc::clone(&engine.home().clock);
    let mut listening = Listening::begin(clock, given.pause)?;
    let handler = handler(engine);
    listening.serve(given.opening, Arc::clone(&handler), loopback_guard(token.clone()))?;
    let mut opened = None;
    if let Some(network) = network {
        let door = bound(&network.address)?;
        opened = Some(door.place);
        listening.serve(tcp_opening(door.listener), handler, named_guard(engine))?;
    }
    let door = Door { address: given.place.to_string(), token: Secret::new(token) };
    Ok(Host { home: engine.home().clone(), door, network: opened, listening })
}

impl Host {
    pub fn open(engine: &Arc<Engine>) -> Result<Self, Fault> {
        Self::open_given(engine, Given::loopback().map_err(Fault::failed)?)
    }

    pub fn open_given(engine: &Arc<Engine>, given: Given) -> Result<Self, Fault> {
        let token = fresh()?;
        let network = network_door(&engine.config()?);
        let host = hosted(engine, token, given, network.as_ref()).map_err(Fault::failed)?;
        door::announce(&host.home, &host.door)?;
        Ok(host)
    }

    #[must_use]
    pub const fn network(&self) -> Option<SocketAddr> {
        self.network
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

fn handler(engine: &Arc<Engine>) -> Handler {
    let engine = Arc::clone(engine);
    Arc::new(move |asked: &Inbound| -> Answered {
        let Some(name) = asked.path.strip_prefix("/v1/") else {
            return refused(
                HttpStatus::NotFound,
                "the calls live under /v1/: search, read, collections, sync, status, stop",
            );
        };
        let answered =
            requests::decoded(name, &asked.body).and_then(|call| call_with(engine.as_ref(), &call, &asked.reach));
        match answered {
            Ok(reply) => Answered { status: HttpStatus::Ok, body: replies::encoded(&reply) },
            Err(fault) => faulted(&fault),
        }
    })
}

fn faulted(fault: &Fault) -> Answered {
    let status = match fault {
        Fault::Refused(_) => HttpStatus::BadRequest,
        Fault::Failed(_) | Fault::Unreachable(_) => HttpStatus::Failed,
    };
    refused(status, &fault.to_string())
}
