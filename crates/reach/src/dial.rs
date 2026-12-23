use std::io;
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::sync_channel;
use std::time::Duration;

use sift_core::time::{Clock, Deadline, spanned};
use sift_sched::pool::spawned;
use sift_store::disk::SystemClock;

use crate::network::{Network, SystemNetwork};

const LEAST_SHARE: Duration = Duration::from_millis(1);
const NAMES_NOTHING: &str = "the name leads to no address";

#[derive(Clone)]
pub struct Dialer {
    network: Arc<dyn Network>,
    pub(crate) clock: Arc<dyn Clock>,
}

impl Default for Dialer {
    fn default() -> Self {
        Self::timed(Arc::new(SystemClock::default()))
    }
}

fn late(what: &str, most: Duration) -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, format!("{what} within {}", spanned(most)))
}

impl Dialer {
    #[must_use]
    pub fn new(network: Arc<dyn Network>, clock: Arc<dyn Clock>) -> Self {
        Self { network, clock }
    }

    #[must_use]
    pub fn timed(clock: Arc<dyn Clock>) -> Self {
        Self::new(Arc::new(SystemNetwork), clock)
    }

    pub fn connected(&self, address: &str, most: Duration) -> io::Result<TcpStream> {
        let deadline = Deadline::within(self.clock.as_ref(), most);
        let places = self.places(address, most)?;
        let mut last = io::Error::new(io::ErrorKind::NotFound, NAMES_NOTHING);
        for (place, waiting) in places.iter().zip((1..=places.len()).rev()) {
            let left = deadline.left(self.clock.as_ref());
            if left.is_zero() {
                return Err(late("no address of it answered", most));
            }
            let share = left.div_f64(f64::from(u32::try_from(waiting).unwrap_or(u32::MAX)));
            match self.network.connect(place, share.max(LEAST_SHARE)) {
                Ok(stream) => return Ok(stream),
                Err(error) => last = error,
            }
        }
        Err(last)
    }

    fn places(&self, address: &str, most: Duration) -> io::Result<Vec<SocketAddr>> {
        address.parse().map_or_else(|_name| self.looked_up(address, most), |place| Ok(vec![place]))
    }

    fn looked_up(&self, address: &str, most: Duration) -> io::Result<Vec<SocketAddr>> {
        let (network, named) = (Arc::clone(&self.network), address.to_owned());
        let (telling, told) = sync_channel(1);
        let looking = spawned("sift-lookup", move || {
            let sent = telling.send(network.places(&named));
            drop(sent);
        })?;
        drop(looking);
        told.recv_timeout(most).map_err(|_unheard| late("the name was not looked up", most))?
    }
}
