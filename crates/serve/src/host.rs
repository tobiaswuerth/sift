use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use sift_engine::door::{self, Door};
use sift_engine::engine::Engine;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_sched::pool::rest;

use crate::http::{Answered, Handler, HttpStatus, Inbound, accepting, refused, same};
use crate::json::{calls, replies};
use crate::token::token;

const ACCEPT_WAKE: Duration = Duration::from_millis(200);
const HOST_DRAIN: Duration = Duration::from_millis(10);
const DRAINS: usize = 500;

pub struct Host {
    home: Home,
    door: Door,
    network: Option<SocketAddr>,
    stop: Arc<AtomicBool>,
    places: Vec<SocketAddr>,
    open: Vec<Arc<AtomicUsize>>,
}

impl Host {
    pub fn open(engine: &Arc<Engine>) -> Result<Self, Fault> {
        let token = token()?;
        let stop = Arc::new(AtomicBool::new(false));
        let bound = |address: &str| TcpListener::bind(address).map_err(|error| unopened(address, &error));
        let local = bound("127.0.0.1:0")?;
        let place = local.local_addr().map_err(|error| unopened("127.0.0.1", &error))?;
        let open = accepting(local, handler(engine, token.clone()), Arc::clone(&stop), Arc::clone(&engine.home.clock))
            .map_err(|error| unopened("127.0.0.1", &error))?;
        let mut host = Self {
            home: engine.home.clone(),
            door: Door { address: place.to_string(), token },
            network: None,
            stop,
            places: vec![place],
            open: vec![open],
        };
        let config = engine.config()?;
        if let Some(listen) = &config.listen {
            let tokenless = "the network door needs a token: open it with `sift door HOST:PORT`";
            let wanted = config.token.ok_or_else(|| Fault::Refused(tokenless.to_owned()))?;
            let network = bound(listen)?;
            let opened = network.local_addr().map_err(|error| unopened(listen, &error))?;
            let open =
                accepting(network, handler(engine, wanted), Arc::clone(&host.stop), Arc::clone(&engine.home.clock))
                    .map_err(|error| unopened(listen, &error))?;
            host.open.push(open);
            host.places.push(opened);
            host.network = Some(opened);
        }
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
        self.stop.store(true, Ordering::SeqCst);
        for place in &self.places {
            let loopback = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), place.port());
            let reachable = if place.ip().is_unspecified() { loopback } else { *place };
            TcpStream::connect_timeout(&reachable, ACCEPT_WAKE).ok();
        }
        door::withdraw(&self.home, &self.door).ok();
        let busy = || self.open.iter().any(|open| open.load(Ordering::SeqCst) > 0);
        for _ in 0..DRAINS {
            if !busy() {
                break;
            }
            rest(HOST_DRAIN);
        }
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
        let call = match calls::decoded(name, &asked.body) {
            Ok(call) => call,
            Err(fault) => return faulted(&fault),
        };
        match engine.call(&call) {
            Ok(reply) => Answered { status: HttpStatus::Ok, body: replies::encoded(&reply).to_string().into_bytes() },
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

fn unopened(address: &str, error: &std::io::Error) -> Fault {
    Fault::Failed(format!("{address} cannot be opened: {error}"))
}
