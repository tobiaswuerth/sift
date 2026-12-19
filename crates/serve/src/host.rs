use std::io;
use std::net::{SocketAddr, TcpListener};
use std::sync::Arc;

use sift_engine::config::Config;
use sift_engine::door::{self, Door};
use sift_engine::engine::Engine;
use sift_engine::fault::Fault;
use sift_engine::home::Home;

use crate::http::door::Listening;
use crate::http::exchange::{Answered, Handler, HttpStatus, Inbound, refused, same};
use crate::token::token;
use crate::wire::{replies, requests};

const LOOPBACK: &str = "127.0.0.1:0";
const TOKENLESS: &str = "the network door needs a token: open it with `sift door HOST:PORT`";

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
    token: String,
}

fn network_door(config: &Config) -> Result<Option<NetworkDoor>, Fault> {
    let Some(address) = &config.listen else { return Ok(None) };
    let token = config.token.clone().ok_or_else(|| Fault::Refused(TOKENLESS.to_owned()))?;
    Ok(Some(NetworkDoor { address: address.clone(), token }))
}

fn hosted(engine: &Arc<Engine>, token: String, network: Option<&NetworkDoor>) -> io::Result<Host> {
    let mut listening = Listening::begin()?;
    let local = bound(LOOPBACK)?;
    listening.serve(local.listener, handler(engine, token.clone()))?;
    let mut opened = None;
    if let Some(network) = network {
        let door = bound(&network.address)?;
        opened = Some(door.place);
        listening.serve(door.listener, handler(engine, network.token.clone()))?;
    }
    let door = Door { address: local.place.to_string(), token };
    Ok(Host { home: engine.home().clone(), door, network: opened, listening })
}

impl Host {
    pub fn open(engine: &Arc<Engine>) -> Result<Self, Fault> {
        let token = token()?;
        let network = network_door(&engine.config()?)?;
        let host = hosted(engine, token, network.as_ref()).map_err(|error| Fault::Failed(error.to_string()))?;
        door::announce(&host.home, &host.door)?;
        Ok(host)
    }

    #[must_use]
    pub const fn network(&self) -> Option<SocketAddr> {
        self.network
    }

    pub fn close(self) -> Result<(), Fault> {
        door::withdraw(&self.home, &self.door)
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        door::withdraw(&self.home, &self.door).ok();
        self.listening.close();
    }
}

fn handler(engine: &Arc<Engine>, token: String) -> Handler {
    let engine = Arc::clone(engine);
    Arc::new(move |asked: &Inbound| -> Answered {
        if !same(&asked.bearer, &token) {
            return refused(
                HttpStatus::Unauthorized,
                "the token is missing or wrong: send Authorization: Bearer TOKEN",
            );
        }
        let Some(name) = asked.path.strip_prefix("/v1/") else {
            return refused(
                HttpStatus::NotFound,
                "the calls live under /v1/: search, read, collections, sync, status, stop",
            );
        };
        let answered = requests::decoded(name, &asked.body).and_then(|call| engine.call(&call));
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
