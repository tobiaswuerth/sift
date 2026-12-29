use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::time::{Clock, Deadline};
use sift_proto::agent::{AgentTold, CloseAnswer};
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::stream::{receive, receive_within, send};
use sift_proto::wired::Wired;
use sift_proto::worker::{SIGN_EVERY, VERSION};
use sift_sched::pool::Task;

use crate::known::WorkerKey;
use crate::machine::{AgentEvent, FilesArrived, MOST_ENGINES};

pub const TOLD_AHEAD: usize = 1 << 9;
pub const MOST_GREETINGS: usize = 64;
pub const MOST_GREETING: u64 = 64 << 10;
pub const ENGINE_GREETING: Duration = Duration::from_secs(5);
const UNTRUSTED: &str = "the token is not the agent's: its own lies in the file agent.token of the agent's folder";
const UNGREETED: &str = "the caller did not begin with an engine's greeting: use the same sift on both ends";
const UNGREETED_IN_TIME: &str = "the caller did not greet as an engine in time: try again";
const LINK_UNSETTLED: &str = "the link to the engine could not be made ready";
const ASK_UNREAD: &str = "what the engine sent could not be read: use the same sift on both ends";
const LINK_LOST: &str = "the connection to the engine was lost";
const AGENT_FULL: &str = "the agent serves as many engines as it can: end one of them first";
const ENGINE_OTHER_RELEASE: &str = "the engine is of another release of sift than the agent: end the agent on its machine with `sift agent \
     --end`; sift's own agent is started anew by the next call, one that listens is started there by hand";

pub type Spawning = Arc<dyn Fn(String, Task) -> io::Result<()> + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vicinity {
    Near,
    Far,
}

pub trait LinkAtGreeting: Send {
    fn greeting(&mut self) -> &mut dyn Read;

    fn greeted(self: Box<Self>) -> io::Result<Box<dyn Read + Send>>;
}

pub struct EngineWires {
    pub to: Box<dyn Write + Send>,
    pub from: Box<dyn LinkAtGreeting>,
    pub hang_up: Box<dyn Fn() + Send + Sync>,
    pub caller: Vicinity,
}

pub type EngineArriving = Box<dyn FnOnce() -> io::Result<EngineWires> + Send>;

pub trait EngineDoor: Send {
    fn arrived(&mut self) -> io::Result<EngineArriving>;
}

pub enum FilesNews {
    Arriving { package: ContentHash, arrived: FilesArrived },
    Coming { package: ContentHash, folder: String },
    Brought { package: ContentHash, failed: Option<String> },
}

pub type FilesTold = Arc<dyn Fn(FilesNews) + Send + Sync>;

pub type PackageLocator = Arc<dyn Fn(Vicinity, PackageAt, FilesTold) -> Option<PackageAt> + Send + Sync>;

pub(crate) struct EngineHeld {
    pub(crate) out: SyncSender<AgentTold>,
}

pub(crate) fn write_on<M: Wired>(mut to: Box<dyn Write + Send>, waiting: &Receiver<M>) {
    let mut goes_on = |waited: Result<M, RecvTimeoutError>| match waited {
        Ok(message) => send(&mut to, &message).is_ok(),
        Err(end) => end == RecvTimeoutError::Timeout,
    };
    while goes_on(waiting.recv_timeout(SIGN_EVERY)) {}
}

struct HurriedGreeting<'a> {
    from: &'a mut dyn Read,
    clock: &'a dyn Clock,
    until: Deadline,
}

impl Read for HurriedGreeting<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.until.passed(self.clock) {
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        self.from.read(buf)
    }
}

struct GreetingPlace<'a> {
    taken: &'a Mutex<usize>,
}

impl<'a> GreetingPlace<'a> {
    fn take(taken: &'a Mutex<usize>) -> Option<Self> {
        let mut held = locked(taken);
        (*held < MOST_GREETINGS).then(|| {
            *held = held.saturating_add(1);
            Self { taken }
        })
    }
}

impl Drop for GreetingPlace<'_> {
    fn drop(&mut self) {
        let mut held = locked(self.taken);
        *held = held.saturating_sub(1);
    }
}

enum Greeted {
    Engine,
    Ender,
    Late,
    Refused(String),
}

fn unheard(error: &io::Error) -> String {
    let unread = matches!(error.kind(), io::ErrorKind::InvalidData | io::ErrorKind::Other);
    format!("{}: {error}", if unread { ASK_UNREAD } else { LINK_LOST })
}

#[derive(Default)]
pub(crate) struct EnginesJoined {
    pub(crate) next: u32,
    pub(crate) held: BTreeMap<u32, EngineHeld>,
}

pub(crate) enum AgentHeard {
    Event(AgentEvent),
    Worker { worker: WorkerKey, life: u64, event: AgentEvent },
    Gone { engine: u32, why: Option<String> },
    Ending { out: SyncSender<CloseAnswer> },
    Close,
}

pub(crate) struct Greeter {
    pub(crate) token: String,
    pub(crate) lying: PackageLocator,
    pub(crate) engines: Arc<Mutex<EnginesJoined>>,
    pub(crate) events: SyncSender<AgentHeard>,
    pub(crate) spawn: Spawning,
    pub(crate) clock: Arc<dyn Clock>,
}

#[derive(Clone, Copy)]
struct EngineJoined {
    engine: u32,
    caller: Vicinity,
}

fn fetch_event(news: FilesNews) -> AgentEvent {
    match news {
        FilesNews::Coming { package, folder } => AgentEvent::Fetching { package, folder },
        FilesNews::Arriving { package, arrived } => AgentEvent::Arriving { package, arrived },
        FilesNews::Brought { package, failed } => AgentEvent::Fetched { package, failed },
    }
}

fn same(given: &str, own: &str) -> bool {
    let differing = given.bytes().zip(own.bytes()).fold(0_u8, |seen, (one, other)| seen | (one ^ other));
    given.len() == own.len() && differing == 0
}

fn turn_away(mut to: Box<dyn Write + Send>, told: &AgentTold) {
    drop(send(&mut to, told));
}

impl Greeter {
    fn greeted(&self, from: &mut dyn Read) -> Greeted {
        let clock = self.clock.as_ref();
        let mut hurried = HurriedGreeting { from, clock, until: Deadline::within(clock, ENGINE_GREETING) };
        let trusted = |token: &str| same(token, &self.token);
        match receive_within::<EngineAsk>(&mut hurried, MOST_GREETING) {
            Ok(Some(EngineAsk::Join { version: VERSION, token, .. })) if trusted(&token) => Greeted::Engine,
            Ok(Some(EngineAsk::Close { token })) if trusted(&token) => Greeted::Ender,
            Ok(Some(EngineAsk::Join { version: VERSION, .. } | EngineAsk::Close { .. })) => {
                Greeted::Refused(UNTRUSTED.to_owned())
            }
            Ok(Some(EngineAsk::Join { .. })) => Greeted::Refused(ENGINE_OTHER_RELEASE.to_owned()),
            Ok(Some(_) | None) => Greeted::Refused(UNGREETED.to_owned()),
            Err(error) if error.kind() == io::ErrorKind::TimedOut => Greeted::Late,
            Err(error) => Greeted::Refused(format!("{UNGREETED}: {error}")),
        }
    }

    fn seat(&self, to: Box<dyn Write + Send>, hang_up: Box<dyn Fn() + Send + Sync>) -> Option<u32> {
        let mut engines = locked(&self.engines);
        if engines.held.len() >= MOST_ENGINES {
            drop(engines);
            turn_away(to, &AgentTold::NotNow { call: 0, reason: AGENT_FULL.to_owned() });
            hang_up();
            return None;
        }
        let (out, waiting) = sync_channel(TOLD_AHEAD);
        let telling = move || {
            write_on(to, &waiting);
            hang_up();
        };
        if (self.spawn)("sift-agent-told".to_owned(), Box::new(telling)).is_err() {
            return None;
        }
        engines.next = engines.next.saturating_add(1);
        let engine = engines.next;
        engines.held.insert(engine, EngineHeld { out });
        Some(engine)
    }

    fn join(&self, arriving: EngineArriving, greeting: &Mutex<usize>) {
        let Some(place) = GreetingPlace::take(greeting) else { return };
        let Ok(EngineWires { to, mut from, hang_up, caller }) = arriving() else { return };
        match self.greeted(from.greeting()) {
            Greeted::Engine => {}
            Greeted::Ender => {
                let (out, waiting) = sync_channel::<CloseAnswer>(1);
                drop(self.events.send(AgentHeard::Ending { out }));
                write_on(to, &waiting);
                drop(self.events.send(AgentHeard::Close));
                return hang_up();
            }
            Greeted::Late => {
                turn_away(to, &AgentTold::NotNow { call: 0, reason: UNGREETED_IN_TIME.to_owned() });
                return hang_up();
            }
            Greeted::Refused(reason) => {
                turn_away(to, &AgentTold::Refused { call: 0, reason });
                return hang_up();
            }
        }
        let from = match from.greeted() {
            Ok(from) => from,
            Err(error) => {
                turn_away(to, &AgentTold::NotNow { call: 0, reason: format!("{LINK_UNSETTLED}: {error}") });
                return hang_up();
            }
        };
        drop(place);
        let Some(engine) = self.seat(to, hang_up) else { return };
        if self.events.send(AgentHeard::Event(AgentEvent::Joined { engine })).is_ok() {
            self.hear(EngineJoined { engine, caller }, from);
        }
    }

    fn placed(&self, caller: Vicinity, ask: EngineAsk) -> EngineAsk {
        let EngineAsk::Uses { model, package, beside } = ask else { return ask };
        let events = self.events.clone();
        let files: FilesTold = Arc::new(move |news| drop(events.send(AgentHeard::Event(fetch_event(news)))));
        let here = |told: PackageAt| {
            let absent = PackageAt { folder: String::new(), hash: told.hash, kind: told.kind };
            (self.lying)(caller, told, Arc::clone(&files)).unwrap_or(absent)
        };
        EngineAsk::Uses { model, package: here(package), beside: beside.map(here) }
    }

    fn hear(&self, joined: EngineJoined, mut from: Box<dyn Read + Send>) {
        let EngineJoined { engine, caller } = joined;
        let mut passing = true;
        let why = loop {
            match receive::<EngineAsk>(&mut from) {
                Ok(Some(_)) if !passing => return,
                Ok(Some(asked)) => {
                    let event = AgentEvent::Asked { engine, ask: self.placed(caller, asked) };
                    passing = self.events.send(AgentHeard::Event(event)).is_ok();
                }
                Ok(None) => break None,
                Err(error) => break Some(unheard(&error)),
            }
        };
        drop(self.events.send(AgentHeard::Gone { engine, why }));
    }
}

pub(crate) struct Admitting {
    pub(crate) greeter: Arc<Greeter>,
    pub(crate) places: Arc<Mutex<usize>>,
    pub(crate) spawn: Spawning,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) stop: Arc<AtomicBool>,
}

pub(crate) fn admit(mut door: Box<dyn EngineDoor>, admitting: &Admitting) {
    while !admitting.stop.load(Ordering::SeqCst) {
        let Ok(arriving) = door.arrived() else {
            admitting.clock.rest(SIGN_EVERY);
            continue;
        };
        let (greeter, places) = (Arc::clone(&admitting.greeter), Arc::clone(&admitting.places));
        let greeting = move || greeter.join(arriving, &places);
        if (admitting.spawn)("sift-agent-engine".to_owned(), Box::new(greeting)).is_err() {
            admitting.clock.rest(SIGN_EVERY);
        }
    }
}
