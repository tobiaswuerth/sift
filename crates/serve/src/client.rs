use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::{Asker, locked};
use sift_core::time::Clock;
use sift_engine::call::Call;
use sift_engine::door::{self, Door};
use sift_engine::far::CallWait;
use sift_engine::fault::Fault;
use sift_engine::home::{Home, standing};
use sift_engine::reply::Reply;
use sift_reach::dial::Dialer;
use sift_reach::exchange::PULSE_EVERY;

use crate::http::exchange::{Assurance, Post, Posted};
use crate::http::marks::{Whose, whose};
use crate::http::post::post;
use crate::http::secured::GREETING;

const DOOR_REACH: Duration = Duration::from_secs(20);
const DOOR_POLL: Duration = Duration::from_millis(50);
pub const MARK_ANSWER: Duration = Duration::from_secs(2);

pub type EngineStart = Arc<dyn Fn(&Home) -> Result<(), Fault> + Send + Sync>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenedBy {
    This,
    Another,
}

enum Tried {
    Answered(Reply),
    Another(Door),
    Silent(Door),
    Doorless,
}

const MAYBE_TAKEN: &str = "the engine may have taken the call: look at `sift status` before asking again";

const fn repeatable(call: &Call) -> bool {
    matches!(call, Call::Search(_) | Call::Read(_) | Call::Collections | Call::Status | Call::Stop)
}

impl Tried {
    fn door(self) -> Option<Door> {
        match self {
            Self::Another(door) | Self::Silent(door) => Some(door),
            Self::Answered(_) | Self::Doorless => None,
        }
    }
}

enum Awaited {
    Answered(Reply),
    Vacant(Option<Door>),
}

fn engaged(starting: &Mutex<Option<Fault>>, home: &Home) -> Result<bool, Fault> {
    let under_way = locked(starting);
    let held = door::withheld(home);
    drop(under_way);
    held
}

fn announced(home: &Home, left: Option<&Door>) -> bool {
    door::found(home).is_some_and(|door| Some(&door) != left)
}

pub struct Caller {
    home: Home,
    dialer: Dialer,
    start: EngineStart,
    marking: Duration,
    starting: Mutex<Option<Fault>>,
    starts: AtomicU64,
    opening: AtomicBool,
}

pub(crate) fn clocked(caller: &Caller) -> Arc<dyn Clock> {
    Arc::clone(&caller.home.clock)
}

pub(crate) fn starting_engine(caller: &Caller) -> bool {
    caller.opening.load(Ordering::SeqCst)
}

pub(crate) fn call_for(caller: &Caller, call: &Call, asker: &Asker) -> Result<Reply, Fault> {
    let mut seen = caller.starts.load(Ordering::SeqCst);
    let mut tried = caller.tried(call, asker)?;
    if let Tried::Answered(reply) = tried {
        return Ok(reply);
    }
    standing(&caller.home)?;
    loop {
        let left = match caller.awaited(call, tried, asker)? {
            Awaited::Answered(reply) => return Ok(reply),
            Awaited::Vacant(left) => left,
        };
        let opened = caller.opened(seen, left.as_ref())?;
        seen = caller.starts.load(Ordering::SeqCst);
        tried = caller.tried(call, asker)?;
        if opened == OpenedBy::This {
            return match caller.awaited(call, tried, asker)? {
                Awaited::Answered(reply) => Ok(reply),
                Awaited::Vacant(_) => Err(caller.unanswered("ended before it answered")),
            };
        }
    }
}

impl Caller {
    #[must_use]
    pub fn new(home: Home, start: EngineStart) -> Self {
        Self::asking(home, start, MARK_ANSWER)
    }

    #[must_use]
    pub fn asking(home: Home, start: EngineStart, marking: Duration) -> Self {
        let dialer = Dialer::timed(Arc::clone(&home.clock));
        let (starting, starts, opening) = (Mutex::default(), AtomicU64::default(), AtomicBool::default());
        Self { home, dialer, start, marking, starting, starts, opening }
    }

    pub fn call(&self, call: &Call) -> Result<Reply, Fault> {
        call_for(self, call, &Asker::default())
    }

    pub fn reach(&self, call: &Call) -> Result<Option<Reply>, Fault> {
        let asker = Asker::default();
        Ok(match self.awaited(call, self.tried(call, &asker)?, &asker)? {
            Awaited::Answered(reply) => Some(reply),
            Awaited::Vacant(_) => None,
        })
    }

    fn tried(&self, call: &Call, asker: &Asker) -> Result<Tried, Fault> {
        let Some(door) = door::found(&self.home) else { return Ok(Tried::Doorless) };
        match whose(&self.dialer, &door, self.marking) {
            Whose::Own => {}
            Whose::Another => return Ok(Tried::Another(door)),
            Whose::Nobody => return Ok(Tried::Silent(door)),
        }
        let token = door.token.as_str();
        let (address, trust) = (&door.address, Assurance::Signed);
        let request = Post { address, token, call, trust, greeting: GREETING, pulse: PULSE_EVERY, asker };
        match post(&self.dialer, &request, CallWait::WhileAlive) {
            Ok(reply) => Ok(Tried::Answered(reply)),
            Err(Posted::Settled(fault)) => Err(fault),
            Err(Posted::Gone(_)) if matches!(call, Call::Stop) => Ok(Tried::Answered(Reply::Stopping { note: None })),
            Err(Posted::Gone(said)) if !repeatable(call) => Err(Fault::Unreachable(format!("{said}: {MAYBE_TAKEN}"))),
            Err(Posted::Unreachable(_) | Posted::Gone(_) | Posted::Foreign(_)) => Ok(Tried::Silent(door)),
        }
    }

    fn awaited(&self, call: &Call, mut tried: Tried, asker: &Asker) -> Result<Awaited, Fault> {
        let begun = self.home.clock.now();
        let mut late = false;
        loop {
            if let Tried::Answered(reply) = tried {
                return Ok(Awaited::Answered(reply));
            }
            if !engaged(&self.starting, &self.home)? {
                return Ok(Awaited::Vacant(tried.door()));
            }
            if late {
                return Err(self.withholding(&tried));
            }
            self.home.clock.rest(DOOR_POLL);
            late = self.home.clock.now().since(begun) >= DOOR_REACH;
            tried = self.tried(call, asker)?;
        }
    }

    fn opened(&self, seen: u64, left: Option<&Door>) -> Result<OpenedBy, Fault> {
        let mut failed = locked(&self.starting);
        if self.starts.load(Ordering::SeqCst) != seen {
            return failed.clone().map_or(Ok(OpenedBy::Another), Err);
        }
        if announced(&self.home, left) {
            return Ok(OpenedBy::Another);
        }
        self.opening.store(true, Ordering::SeqCst);
        let opened = self.open(left);
        self.opening.store(false, Ordering::SeqCst);
        *failed = opened.as_ref().err().cloned();
        self.starts.fetch_add(1, Ordering::SeqCst);
        opened.map(|()| OpenedBy::This)
    }

    fn open(&self, left: Option<&Door>) -> Result<(), Fault> {
        door::forget_reason(&self.home)?;
        (self.start)(&self.home)?;
        let started = self.home.clock.now();
        while !announced(&self.home, left) {
            if let Some(reason) = door::reason_left(&self.home)? {
                let folder = self.home.folder.display();
                return Err(Fault::Unreachable(format!("the engine of {folder} could not start: {reason}")));
            }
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
                "{folder} is still held, by an engine that starts or ends or by another sift command: try again in a \
                 moment"
            )),
            Tried::Silent(_) | Tried::Answered(_) => Fault::Unreachable(format!(
                "an engine holds {folder}, and its door did not answer: try again in a moment"
            )),
            Tried::Another(_) => Fault::Refused(format!(
                "an engine holds {folder}, but its door does not answer as this sift's does: it may be an older sift \
                 that still runs: end its process"
            )),
        }
    }
}
