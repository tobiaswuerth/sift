use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use sift_core::text::told;
use sift_sched::pool::rested;

use crate::door::{self, Door};
use crate::engine::Engine;
use crate::home::Home;
use crate::http::{Answered, Asked, Handler, Status, accepting, refused, same};
use crate::json::{calls, replies};

const WAKE: Duration = Duration::from_millis(200);
const DRAIN: Duration = Duration::from_millis(10);
/// At most five seconds of waiting for the calls in flight.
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
    pub fn open(engine: &Arc<Engine>) -> Result<Self, String> {
        let token = door::token()?;
        let stop = Arc::new(AtomicBool::new(false));
        let bound =
            |address: &str| TcpListener::bind(address).map_err(|error| format!("{address} cannot be opened: {error}"));
        let local = bound("127.0.0.1:0")?;
        let place = local.local_addr().map_err(told)?;
        let open =
            accepting(local, handler(engine, token.clone()), Arc::clone(&stop), Arc::clone(&engine.home().clock))
                .map_err(told)?;
        let mut host = Self {
            home: engine.home().clone(),
            door: Door { address: place.to_string(), token },
            network: None,
            stop,
            places: vec![place],
            open: vec![open],
        };
        let config = engine.config()?;
        if let Some(listen) = &config.listen {
            let wanted = config.token.ok_or("the network door needs a token: open it with `sift door HOST:PORT`")?;
            let network = bound(listen)?;
            let opened = network.local_addr().map_err(told)?;
            let open =
                accepting(network, handler(engine, wanted), Arc::clone(&host.stop), Arc::clone(&engine.home().clock))
                    .map_err(told)?;
            host.open.push(open);
            host.places.push(opened);
            host.network = Some(opened);
        }
        door::opened(&host.home, &host.door)?;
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
            TcpStream::connect_timeout(&reachable, WAKE).ok();
        }
        door::closed(&self.home, &self.door).ok();
        // The calls already taken are answered before the host is gone, a stop call's own answer among them.
        let busy = || self.open.iter().any(|open| open.load(Ordering::SeqCst) > 0);
        for _ in 0..DRAINS {
            if !busy() {
                break;
            }
            rested(DRAIN);
        }
    }
}

fn handler(engine: &Arc<Engine>, token: String) -> Handler {
    let engine = Arc::clone(engine);
    Arc::new(move |asked: &Asked| -> Answered {
        if !same(&asked.bearer, &token) {
            return refused(Status::Unauthorized, "the token is missing or wrong: send Authorization: Bearer TOKEN");
        }
        let Some(name) = asked.path.strip_prefix("/v1/") else {
            return refused(
                Status::NotFound,
                "the calls live under /v1/: search, read, collections, sync, status, stop",
            );
        };
        let call = match calls::decoded(name, &asked.body) {
            Ok(call) => call,
            Err(reason) => return refused(Status::BadRequest, &reason),
        };
        match engine.call(&call) {
            Ok(reply) => Answered { status: Status::Ok, body: replies::encoded(&reply).to_string().into_bytes() },
            Err(reason) => refused(Status::BadRequest, &reason),
        }
    })
}
