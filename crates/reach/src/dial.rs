use std::io;
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_store::clock::SystemClock;

use crate::lookup::{Lookups, late};
use crate::network::{Network, SystemNetwork};

const LEAST_SHARE: Duration = Duration::from_millis(1);
const NAMES_NOTHING: &str = "the name leads to no address";

#[derive(Clone)]
pub struct Dialer {
    network: Arc<dyn Network>,
    lookups: Lookups,
    pub(crate) clock: Arc<dyn Clock>,
}

impl Default for Dialer {
    fn default() -> Self {
        Self::timed(Arc::new(SystemClock::default()))
    }
}

impl Dialer {
    #[must_use]
    pub fn new(network: Arc<dyn Network>, clock: Arc<dyn Clock>) -> Self {
        Self { network, lookups: Lookups::default(), clock }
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

    pub fn places(&self, address: &str, most: Duration) -> io::Result<Vec<SocketAddr>> {
        address.parse().map_or_else(|_name| self.lookups.places(&self.network, address, most), |place| Ok(vec![place]))
    }
}
