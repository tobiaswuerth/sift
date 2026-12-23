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
use crate::wire::{replies, requests};

const DOOR_REACH: Duration = Duration::from_secs(20);
const DOOR_POLL: Duration = Duration::from_millis(50);
const CALL_ANSWER: Duration = Duration::from_secs(120);

pub type EngineStart = Arc<dyn Fn(&Home) -> Result<(), Fault> + Send + Sync>;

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
        let starting = locked(&self.starting);
        if let Some(reply) = self.released(call, &mut stale)? {
            return Ok(reply);
        }
        (self.start)(&self.home)?;
        let (started, before) = (self.home.clock.now(), stale.clone());
        loop {
            if let Some(reply) = self.reached(call, &mut stale)? {
                drop(starting);
                return Ok(reply);
            }
            if stale != before {
                return Err(self.unanswered("ended before it answered"));
            }
            if self.home.clock.now().since(started) >= DOOR_REACH {
                return Err(self.unanswered("did not open its door"));
            }
            self.home.clock.rest(DOOR_POLL);
        }
    }

    fn unanswered(&self, what: &str) -> Fault {
        let folder = self.home.folder.display();
        Fault::Unreachable(format!("the engine of {folder} {what}: run `sift serve` to see why"))
    }

    pub fn reach(&self, call: &Call) -> Result<Option<Reply>, Fault> {
        let mut stale = None;
        let reply = self.reached(call, &mut stale)?;
        if reply.is_some() || stale.is_none() { Ok(reply) } else { self.released(call, &mut stale) }
    }

    fn released(&self, call: &Call, stale: &mut Option<Door>) -> Result<Option<Reply>, Fault> {
        let begun = self.home.clock.now();
        loop {
            let reply = self.reached(call, stale)?;
            if reply.is_some() || !door::withheld(&self.home)? {
                return Ok(reply);
            }
            if self.home.clock.now().since(begun) >= DOOR_REACH {
                return Err(self.withholding());
            }
            self.home.clock.rest(DOOR_POLL);
        }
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
            let (path, body) = (format!("/v1/{}", call.name()), requests::encoded(call));
            let token = door.token.as_str();
            let request = Post { address: &door.address, path: &path, token, body: &body, trust: Assurance::Signed };
            match post(&self.dialer, &request, call.patience().saturating_add(CALL_ANSWER)) {
                Ok(received) => return replies::settled(call, received.status, &received.body).map(Some),
                Err(Posted::Failed(reason)) => return Err(Fault::Failed(reason)),
                Err(Posted::Unreachable(_) | Posted::Gone(_) | Posted::Foreign(_)) => *stale = Some(door),
            }
        }
        Ok(None)
    }
}
