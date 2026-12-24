use std::sync::atomic::{AtomicU64, Ordering};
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
use crate::http::marks::{Whose, whose};
use crate::http::post::post;
use crate::http::secured::GREETING;

const DOOR_REACH: Duration = Duration::from_secs(20);
const DOOR_POLL: Duration = Duration::from_millis(50);
const CALL_ANSWER: Duration = Duration::from_secs(120);
pub const MARK_ANSWER: Duration = Duration::from_secs(2);

pub type EngineStart = Arc<dyn Fn(&Home) -> Result<(), Fault> + Send + Sync>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenedBy {
    This,
    Another,
}

enum Tried {
    Answered(Reply),
    Another,
    Silent,
    Doorless,
}

fn engaged(starting: &Mutex<Option<Fault>>, home: &Home) -> Result<bool, Fault> {
    let under_way = locked(starting);
    let held = door::withheld(home);
    drop(under_way);
    held
}

pub struct Caller {
    home: Home,
    dialer: Dialer,
    start: EngineStart,
    marking: Duration,
    starting: Mutex<Option<Fault>>,
    starts: AtomicU64,
}

impl Caller {
    #[must_use]
    pub fn new(home: Home, start: EngineStart) -> Self {
        Self::asking(home, start, MARK_ANSWER)
    }

    #[must_use]
    pub fn asking(home: Home, start: EngineStart, marking: Duration) -> Self {
        let dialer = Dialer::timed(Arc::clone(&home.clock));
        Self { home, dialer, start, marking, starting: Mutex::default(), starts: AtomicU64::default() }
    }

    pub fn call(&self, call: &Call) -> Result<Reply, Fault> {
        let mut seen = self.starts.load(Ordering::SeqCst);
        let mut tried = self.tried(call)?;
        if let Tried::Answered(reply) = tried {
            return Ok(reply);
        }
        standing(&self.home)?;
        loop {
            if let Some(reply) = self.answered(call, tried)? {
                return Ok(reply);
            }
            let opened = self.opened(seen)?;
            seen = self.starts.load(Ordering::SeqCst);
            tried = self.tried(call)?;
            if opened == OpenedBy::This {
                return self.answered(call, tried)?.ok_or_else(|| self.unanswered("ended before it answered"));
            }
        }
    }

    pub fn reach(&self, call: &Call) -> Result<Option<Reply>, Fault> {
        match self.tried(call)? {
            Tried::Doorless => Ok(None),
            tried @ (Tried::Answered(_) | Tried::Another | Tried::Silent) => self.answered(call, tried),
        }
    }

    fn tried(&self, call: &Call) -> Result<Tried, Fault> {
        let Some(door) = door::found(&self.home) else { return Ok(Tried::Doorless) };
        match whose(&self.dialer, &door, self.marking) {
            Whose::Own => {}
            Whose::Another => return Ok(Tried::Another),
            Whose::Nobody => return Ok(Tried::Silent),
        }
        let token = door.token.as_str();
        let request = Post { address: &door.address, token, call, trust: Assurance::Signed, greeting: GREETING };
        match post(&self.dialer, &request, call.patience().saturating_add(CALL_ANSWER)) {
            Ok(reply) => Ok(Tried::Answered(reply)),
            Err(Posted::Settled(fault)) => Err(fault),
            Err(Posted::Unreachable(_) | Posted::Gone(_) | Posted::Foreign(_)) => Ok(Tried::Silent),
        }
    }

    fn answered(&self, call: &Call, mut tried: Tried) -> Result<Option<Reply>, Fault> {
        let begun = self.home.clock.now();
        let mut late = false;
        loop {
            if let Tried::Answered(reply) = tried {
                return Ok(Some(reply));
            }
            if !engaged(&self.starting, &self.home)? {
                return Ok(None);
            }
            if late {
                return Err(self.withholding(&tried));
            }
            self.home.clock.rest(DOOR_POLL);
            late = self.home.clock.now().since(begun) >= DOOR_REACH;
            tried = self.tried(call)?;
        }
    }

    fn opened(&self, seen: u64) -> Result<OpenedBy, Fault> {
        let mut failed = locked(&self.starting);
        if self.starts.load(Ordering::SeqCst) != seen {
            return failed.clone().map_or(Ok(OpenedBy::Another), Err);
        }
        let opened = self.open(door::found(&self.home).as_ref());
        *failed = opened.as_ref().err().cloned();
        self.starts.fetch_add(1, Ordering::SeqCst);
        opened.map(|()| OpenedBy::This)
    }

    fn open(&self, left: Option<&Door>) -> Result<(), Fault> {
        (self.start)(&self.home)?;
        let started = self.home.clock.now();
        while door::found(&self.home).as_ref().is_none_or(|door| Some(door) == left) {
            if self.home.clock.now().since(started) >= DOOR_REACH {
                return Err(self.unanswered("did not open its door"));
            }
            self.home.clock.rest(DOOR_POLL);
        }
        Ok(())
    }

    fn unanswered(&self, what: &str) -> Fault {
        let folder = self.home.folder.display();
        Fault::Unreachable(format!("the engine of {folder} {what}: run `sift serve` to see why"))
    }

    fn withholding(&self, tried: &Tried) -> Fault {
        let folder = self.home.folder.display();
        match tried {
            Tried::Doorless => Fault::Unreachable(format!(
                "the engine of {folder} is ending and still holds it: try again in a moment"
            )),
            Tried::Silent | Tried::Answered(_) => Fault::Unreachable(format!(
                "an engine holds {folder}, and its door did not answer: try again in a moment"
            )),
            Tried::Another => Fault::Refused(format!(
                "an engine holds {folder}, but its door does not answer as this sift's does: it may be an older sift \
                 that still runs: end its process"
            )),
        }
    }
}
