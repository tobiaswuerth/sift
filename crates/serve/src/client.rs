use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_engine::call::Call;
use sift_engine::door::{self, Door};
use sift_engine::fault::Fault;
use sift_engine::home::{Home, standing};
use sift_engine::reply::Reply;
use sift_reach::dial::Dialer;

use crate::http::exchange::{Assurance, Post, Posted};
use crate::http::post::post;
use crate::http::secured::GREETING;

const DOOR_REACH: Duration = Duration::from_secs(20);
const DOOR_POLL: Duration = Duration::from_millis(50);
const CALL_ANSWER: Duration = Duration::from_secs(120);

pub type EngineStart = Arc<dyn Fn(&Home) -> Result<(), Fault> + Send + Sync>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenedBy {
    This,
    Another,
}

pub struct Caller {
    home: Home,
    dialer: Dialer,
    start: EngineStart,
    starting: Mutex<()>,
}

impl Caller {
    #[must_use]
    pub fn new(home: Home, start: EngineStart) -> Self {
        let dialer = Dialer::timed(Arc::clone(&home.clock));
        Self { home, dialer, start, starting: Mutex::new(()) }
    }

    pub fn call(&self, call: &Call) -> Result<Reply, Fault> {
        let mut stale = None;
        if let Some(reply) = self.reached(call, &mut stale)? {
            return Ok(reply);
        }
        standing(&self.home)?;
        while self.opened(stale.as_ref())? == OpenedBy::Another {
            if let Some(reply) = self.reached(call, &mut stale)? {
                return Ok(reply);
            }
        }
        self.reached(call, &mut stale)?.ok_or_else(|| self.unanswered("ended before it answered"))
    }

    fn opened(&self, stale: Option<&Door>) -> Result<OpenedBy, Fault> {
        let _starting = locked(&self.starting);
        if self.awaited(stale)? {
            return Ok(OpenedBy::Another);
        }
        (self.start)(&self.home)?;
        let started = self.home.clock.now();
        while !self.announced(stale) {
            if self.home.clock.now().since(started) >= DOOR_REACH {
                return Err(self.unanswered("did not open its door"));
            }
            self.home.clock.rest(DOOR_POLL);
        }
        Ok(OpenedBy::This)
    }

    fn announced(&self, stale: Option<&Door>) -> bool {
        door::found(&self.home).is_some_and(|door| Some(&door) != stale)
    }

    fn unanswered(&self, what: &str) -> Fault {
        let folder = self.home.folder.display();
        Fault::Unreachable(format!("the engine of {folder} {what}: run `sift serve` to see why"))
    }

    pub fn reach(&self, call: &Call) -> Result<Option<Reply>, Fault> {
        let mut stale = None;
        if let Some(reply) = self.reached(call, &mut stale)? {
            return Ok(Some(reply));
        }
        if stale.is_none() {
            return Ok(None);
        }
        while self.awaited(stale.as_ref())? {
            if let Some(reply) = self.reached(call, &mut stale)? {
                return Ok(Some(reply));
            }
        }
        Ok(None)
    }

    fn awaited(&self, stale: Option<&Door>) -> Result<bool, Fault> {
        let begun = self.home.clock.now();
        while !self.announced(stale) {
            if !door::withheld(&self.home)? {
                return Ok(false);
            }
            if self.home.clock.now().since(begun) >= DOOR_REACH {
                return Err(self.withholding());
            }
            self.home.clock.rest(DOOR_POLL);
        }
        Ok(true)
    }

    fn withholding(&self) -> Fault {
        let folder = self.home.folder.display();
        if door::found(&self.home).is_none() {
            return Fault::Unreachable(format!(
                "the engine of {folder} is ending and still holds it: try again in a moment"
            ));
        }
        Fault::Refused(format!(
            "an engine holds {folder}, but its door does not answer as this sift's does: it may be an older sift that \
             still runs: end its process"
        ))
    }

    fn reached(&self, call: &Call, stale: &mut Option<Door>) -> Result<Option<Reply>, Fault> {
        while let Some(door) = door::found(&self.home).filter(|door| Some(door) != stale.as_ref()) {
            let token = door.token.as_str();
            let request = Post { address: &door.address, token, call, trust: Assurance::Signed, greeting: GREETING };
            match post(&self.dialer, &request, call.patience().saturating_add(CALL_ANSWER)) {
                Ok(reply) => return Ok(Some(reply)),
                Err(Posted::Settled(fault)) => return Err(fault),
                Err(Posted::Unreachable(_) | Posted::Gone(_) | Posted::Foreign(_)) => *stale = Some(door),
            }
        }
        Ok(None)
    }
}
