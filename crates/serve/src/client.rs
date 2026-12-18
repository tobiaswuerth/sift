use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_sched::pool::rested;
use sift_store::failure::Failure;

use crate::call::Call;
use crate::door::{self, Door};
use crate::engine::{Engine, Options};
use crate::home::Home;
use crate::host::Host;
use crate::http::{Posted, post};
use crate::json::{calls, replies};

const REACH: Duration = Duration::from_secs(20);
const AGAIN: Duration = Duration::from_millis(50);
const ANSWER: Duration = Duration::from_secs(120);

pub struct Caller {
    home: Home,
    options: Options,
    hosted: Mutex<Option<(Arc<Engine>, Host)>>,
}

impl Caller {
    #[must_use]
    pub fn new(home: Home, options: Options) -> Self {
        Self { home, options, hosted: Mutex::new(None) }
    }

    /// Answers a call through the engine that runs for this home, or becomes that engine when none runs.
    pub fn call(&self, call: &Call) -> Result<Vec<u8>, String> {
        if let Some(engine) = locked(&self.hosted).as_ref().map(|(engine, _)| Arc::clone(engine)) {
            return answered(&engine, call);
        }
        let started = self.home.clock.now();
        loop {
            if let Some(body) = self.reach(call)? {
                return Ok(body);
            }
            match Engine::open(self.home.clone(), self.options.clone()) {
                Ok(engine) => {
                    let engine = Arc::new(engine);
                    let host = Host::open(&engine)?;
                    *locked(&self.hosted) = Some((Arc::clone(&engine), host));
                    return answered(&engine, call);
                }
                Err(Failure::Owned(_)) if self.home.clock.now().since(started) < REACH => rested(AGAIN),
                Err(Failure::Owned(folder)) => {
                    return Err(format!(
                        "another sift owns {} but did not answer: stop it, or wait for it",
                        folder.display()
                    ));
                }
                Err(failure) => return Err(failure.to_string()),
            }
        }
    }

    /// Answers a call through the door of the engine that runs for this home; `None` when no engine answers there.
    pub fn reach(&self, call: &Call) -> Result<Option<Vec<u8>>, String> {
        let mut stale: Option<Door> = None;
        while let Some(door) = door::found(&self.home).filter(|door| Some(door) != stale.as_ref()) {
            let body = calls::encoded(call);
            let path = format!("/v1/{}", call.name());
            match post(&door.address, (&path, &door.token), &body, (call.patience() + ANSWER, self.home.clock.as_ref()))
            {
                Ok(answered) if answered.status == 200 => return Ok(Some(answered.body)),
                Ok(answered) => return Err(replies::fault(&answered.body)),
                Err(Posted::Failed(reason)) => return Err(reason),
                // An engine that ended before it answered is gone like one that cannot be reached: every call can be
                // made again, here or by becoming the engine.
                Err(Posted::Unreachable(_) | Posted::Gone(_)) => stale = Some(door),
            }
        }
        Ok(None)
    }

    #[must_use]
    pub fn hosting(&self) -> Option<std::net::SocketAddr> {
        locked(&self.hosted).as_ref().and_then(|(_, host)| host.network())
    }
}

fn answered(engine: &Engine, call: &Call) -> Result<Vec<u8>, String> {
    engine.call(call).map(|reply| replies::encoded(&reply).to_string().into_bytes())
}
