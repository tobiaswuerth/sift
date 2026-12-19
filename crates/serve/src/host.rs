use std::net::{SocketAddr, TcpListener};
use std::sync::Arc;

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

fn unopened(address: &str, error: &std::io::Error) -> Fault {
    Fault::Failed(format!("{address} cannot be opened: {error}"))
}

fn bound(address: &str) -> Result<TcpListener, Fault> {
    TcpListener::bind(address).map_err(|error| unopened(address, &error))
}

impl Host {
    pub fn open(engine: &Arc<Engine>) -> Result<Self, Fault> {
        let token = token()?;
        let mut listening = Listening::begin().map_err(|error| unopened(LOOPBACK, &error))?;
        let local = bound(LOOPBACK)?;
        let place = local.local_addr().map_err(|error| unopened(LOOPBACK, &error))?;
        listening.serve(local, handler(engine, token.clone())).map_err(|error| unopened(LOOPBACK, &error))?;
        let config = engine.config()?;
        let mut network = None;
        if let Some(listen) = &config.listen {
            let wanted = config.token.ok_or_else(|| Fault::Refused(TOKENLESS.to_owned()))?;
            let opened = bound(listen)?;
            network = Some(opened.local_addr().map_err(|error| unopened(listen, &error))?);
            listening.serve(opened, handler(engine, wanted)).map_err(|error| unopened(listen, &error))?;
        }
        let host =
            Self { home: engine.home.clone(), door: Door { address: place.to_string(), token }, network, listening };
        door::announce(&host.home, &host.door)?;
        Ok(host)
    }

    #[must_use]
    pub const fn network(&self) -> Option<SocketAddr> {
        self.network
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
        let answered = requests::decoded(name, &asked.body)
            .and_then(|call| engine.call(&call))
            .and_then(|reply| replies::encoded(&reply));
        match answered {
            Ok(body) => Answered { status: HttpStatus::Ok, body },
            Err(fault) => faulted(&fault),
        }
    })
}

fn faulted(fault: &Fault) -> Answered {
    let status = match fault {
        Fault::Refused(_) => HttpStatus::BadRequest,
        Fault::Failed(_) => HttpStatus::Failed,
        Fault::Unreachable(_) => HttpStatus::BadGateway,
    };
    refused(status, &fault.to_string())
}
