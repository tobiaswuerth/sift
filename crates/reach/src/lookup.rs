use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::spanned;
use sift_sched::pool::{Lost, spawned, unbroken};

use crate::network::Network;

const MOST_UNDERWAY: usize = 64;

struct Unfound {
    kind: io::ErrorKind,
    reason: String,
}

#[derive(Default)]
struct Lookup {
    found: Mutex<Option<Result<Vec<SocketAddr>, Unfound>>>,
    changed: Condvar,
}

impl Lookup {
    fn answer(&self, found: io::Result<Vec<SocketAddr>>) {
        let found = found.map_err(|error| Unfound { kind: error.kind(), reason: error.to_string() });
        *locked(&self.found) = Some(found);
        self.changed.notify_all();
    }
}

#[derive(Clone, Default)]
pub(crate) struct Lookups {
    underway: Arc<Mutex<HashMap<String, Arc<Lookup>>>>,
}

pub(crate) fn late(what: &str, most: Duration) -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, format!("{what} within {}", spanned(most)))
}

fn crowded() -> io::Error {
    let said = format!(
        "{MOST_UNDERWAY} other names are still being looked up: try again when some have been answered, and check \
         this machine's name service if this stays"
    );
    io::Error::new(io::ErrorKind::ResourceBusy, said)
}

fn broken_off(lost: &Lost) -> io::Error {
    io::Error::other(format!("the name was not looked up, as {lost}: try again, and report it if this stays"))
}

impl Lookups {
    pub(crate) fn places(
        &self,
        network: &Arc<dyn Network>,
        address: &str,
        most: Duration,
    ) -> io::Result<Vec<SocketAddr>> {
        let lookup = self.shared(network, address)?;
        let found = awaited(&lookup.changed, locked(&lookup.found), most, |found| found.is_none());
        match found.as_ref() {
            Some(Ok(places)) => Ok(places.clone()),
            Some(Err(unfound)) => Err(io::Error::new(unfound.kind, unfound.reason.clone())),
            None => Err(late("the name was not looked up", most)),
        }
    }

    fn shared(&self, network: &Arc<dyn Network>, address: &str) -> io::Result<Arc<Lookup>> {
        let mut underway = locked(&self.underway);
        if let Some(lookup) = underway.get(address) {
            return Ok(Arc::clone(lookup));
        }
        if underway.len() >= MOST_UNDERWAY {
            return Err(crowded());
        }
        let lookup = Arc::new(Lookup::default());
        let (answering, lookups, network) = (Arc::clone(&lookup), self.clone(), Arc::clone(network));
        let named = address.to_owned();
        let looking = spawned("sift-lookup", move || {
            let found = unbroken(|| network.places(&named)).unwrap_or_else(|lost| Err(broken_off(&lost)));
            locked(&lookups.underway).remove(&named);
            answering.answer(found);
        })?;
        drop(looking);
        underway.insert(address.to_owned(), Arc::clone(&lookup));
        Ok(lookup)
    }
}
