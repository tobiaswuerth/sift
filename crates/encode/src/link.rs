use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::{Clock, millis};
use sift_plan::hung::silent;
use sift_proto::agent::{AgentTold, MachineState};
use sift_proto::asks::{EngineAsk, PackageAt, WorkWaits};
use sift_proto::calls::{AnswerWork, CallHead, CallWork, ModelCall};
use sift_proto::stream::{receive, send};
use sift_proto::worker::{SIGN_EVERY, VERSION};
use sift_sched::pool::Spawn;
use sift_tls::link::Link;

use crate::fault::{LinkLost, WorkerFault};
use crate::linked::{CallSlot, FIRST_SHAPE, GONE, LinkHeld, ModelHeard, StatesHeard, call_fault, loads_long, no_sign};
use crate::role::{Bell, CallShape, LOADS_LONG, Urgency, WorkOwed};
use crate::sharing::{LinkOffer, Uptake};

pub const MOST_PENDING: usize = 128;
pub const MOST_USED: usize = 16;
const UNJOINED: &str = "the agent did not greet: run `sift agent` by hand on its machine to see why";
const AGENT_OTHER_RELEASE: &str = "the agent that runs the models is of another release of sift: end it on its machine with `sift agent --end`; \
     sift's own agent is started anew by the next call, one that listens is started there by hand";
const ANSWERS_UNSTARTED: &str = "no thread could be started for the agent's answers";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelUsed {
    pub package: PackageAt,
    pub beside: Option<PackageAt>,
}

pub struct Wires {
    pub to: Box<dyn Write + Send>,
    pub from: Box<dyn Read + Send>,
    pub hang_up: Box<dyn Fn() + Send + Sync>,
}

impl Wires {
    pub fn over(link: impl Link, reply: Duration) -> io::Result<Self> {
        link.settle(None, Some(reply))?;
        let ending = link.clone();
        Ok(Self { to: Box::new(link.clone()), from: Box::new(link), hang_up: Box::new(move || ending.cut()) })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentPlace {
    Here,
    Elsewhere,
}

#[derive(Clone)]
pub(crate) struct LinkMade {
    pub(crate) agent: String,
    pub(crate) place: AgentPlace,
    pub(crate) number: u64,
}

pub(crate) enum JoinLost {
    Here(String),
    There(WorkerFault),
}

pub(crate) struct Joining<'a> {
    pub(crate) made: LinkMade,
    pub(crate) token: &'a str,
    pub(crate) engine: &'a str,
    pub(crate) uses: &'a [ModelUsed],
    pub(crate) clock: &'a Arc<dyn Clock>,
    pub(crate) spawn: Spawn<'a>,
}

pub(crate) struct UnableHeard {
    pub(crate) reason: String,
    pub(crate) stale: bool,
}

pub(crate) struct CallAsked {
    pub(crate) model: u32,
    pub(crate) urgency: Urgency,
    pub(crate) units: u64,
    pub(crate) work: CallWork,
}

pub(crate) struct LinkShared {
    to: Mutex<Box<dyn Write + Send>>,
    held: Mutex<LinkHeld>,
    changed: Condvar,
    clock: Arc<dyn Clock>,
}

impl LinkShared {
    fn tell(&self, ask: &EngineAsk) -> Result<(), WorkerFault> {
        let sent = send(&mut *locked(&self.to), ask);
        sent.map_err(|error| {
            let cause = || WorkerFault::Ended(format!("{GONE} ({error})"));
            let fault = locked(&self.held).broken.get_or_insert_with(cause).clone();
            self.rouse();
            fault
        })
    }

    fn hear(&self, mut from: Box<dyn Read + Send>) {
        let ended = loop {
            match receive::<AgentTold>(&mut from) {
                Ok(Some(told)) => locked(&self.held).file(told, self.clock.now()),
                Ok(None) => break GONE.to_owned(),
                Err(error) => break format!("{GONE} ({error})"),
            }
            self.rouse();
        };
        locked(&self.held).broken.get_or_insert(WorkerFault::Ended(ended));
        self.rouse();
    }

    fn rouse(&self) {
        locked(&self.held).ring();
        self.changed.notify_all();
    }

    fn await_greeting(&self) -> Result<(), WorkerFault> {
        let began = self.clock.now();
        let pending = |held: &mut LinkHeld| held.joined.is_none() && held.broken.is_none();
        let mut held = locked(&self.held);
        loop {
            match (held.joined, &held.broken) {
                (_, Some(fault)) => return Err(fault.clone()),
                (Some(VERSION), None) => return Ok(()),
                (Some(_), None) => return Err(WorkerFault::Refused(AGENT_OTHER_RELEASE.to_owned())),
                (None, None) if silent(began, self.clock.now()) => return Err(WorkerFault::Ended(UNJOINED.to_owned())),
                (None, None) => held = awaited(&self.changed, held, SIGN_EVERY, pending),
            }
        }
    }
}

pub(crate) struct AgentLink {
    shared: Arc<LinkShared>,
    hang_up: Box<dyn Fn() + Send + Sync>,
    pub(crate) made: LinkMade,
}

pub(crate) fn ask_state(link: &AgentLink) -> Result<u64, WorkerFault> {
    let mine = locked(&link.shared.held).states.ask();
    link.shared.tell(&EngineAsk::Status).map(|()| mine)
}

pub(crate) fn serves(link: &AgentLink, model: u32) -> bool {
    link.offer(model, None).stands && link.unable(model).is_none()
}

pub(crate) fn lost_afar(link: &AgentLink, fault: &WorkerFault) -> Option<LinkLost> {
    let LinkMade { agent, place, number } = &link.made;
    let broken = matches!(fault, WorkerFault::Ended(_)) && link.broken().as_ref() == Some(fault);
    let afar = broken && *place == AgentPlace::Elsewhere;
    afar.then(|| LinkLost { agent: agent.clone(), link: *number })
}

impl AgentLink {
    pub(crate) fn joined(wires: Wires, joining: &Joining<'_>) -> Result<Self, JoinLost> {
        let Wires { mut to, from, hang_up } = wires;
        let join =
            EngineAsk::Join { version: VERSION, token: joining.token.to_owned(), engine: joining.engine.to_owned() };
        let unjoined = |error: std::io::Error| JoinLost::There(WorkerFault::Ended(format!("{UNJOINED} ({error})")));
        send(&mut to, &join).map_err(unjoined)?;
        let now = joining.clock.now();
        let used = || (1_u32..).zip(joining.uses.iter().take(MOST_USED));
        let models = used().map(|(model, used)| (model, ModelHeard::new(used.package.hash, now))).collect();
        let held = LinkHeld {
            next: 1,
            asked: HashMap::new(),
            models,
            heard: now,
            joined: None,
            broken: None,
            states: StatesHeard::default(),
        };
        let shared = Arc::new(LinkShared {
            to: Mutex::new(to),
            held: Mutex::new(held),
            changed: Condvar::new(),
            clock: Arc::clone(joining.clock),
        });
        let hearing = Arc::clone(&shared);
        let started = (joining.spawn)("sift-agent-answers".to_owned(), Box::new(move || hearing.hear(from)));
        let link = Self { shared, hang_up, made: joining.made.clone() };
        started.map_err(|error| JoinLost::Here(format!("{ANSWERS_UNSTARTED}: {error}")))?;
        link.shared.await_greeting().map_err(JoinLost::There)?;
        for (model, ModelUsed { package, beside }) in used() {
            let named = EngineAsk::Uses { model, package: package.clone(), beside: beside.clone() };
            link.shared.tell(&named).map_err(JoinLost::There)?;
        }
        Ok(link)
    }

    pub(crate) fn broken(&self) -> Option<WorkerFault> {
        locked(&self.shared.held).broken.clone()
    }

    pub(crate) fn offer(&self, model: u32, fitting: Option<CallShape>) -> LinkOffer {
        let held = locked(&self.shared.held);
        let Some(heard) = held.models.get(&model) else {
            return LinkOffer { taking: Uptake::Unable, stands: false, outstanding: 0, each: None };
        };
        let fits = |call: CallShape| call.rows <= heard.shape.rows && (call.size <= heard.shape.size || call.rows == 1);
        let room = heard.sent < heard.ahead && fitting.is_none_or(fits);
        LinkOffer {
            taking: if room { Uptake::Room } else { Uptake::Full },
            stands: heard.stands,
            outstanding: heard.outstanding,
            each: (heard.pace.calls() > 0).then(|| heard.pace.unit_time().each),
        }
    }

    pub(crate) fn unable(&self, model: u32) -> Option<UnableHeard> {
        let held = locked(&self.shared.held);
        let unable = held.models.get(&model)?.unable.as_ref()?;
        Some(UnableHeard { reason: unable.reason.clone(), stale: silent(unable.at, self.shared.clock.now()) })
    }

    pub(crate) fn shape(&self, model: u32) -> CallShape {
        locked(&self.shared.held).models.get(&model).map_or(FIRST_SHAPE, |heard| heard.shape)
    }

    pub(crate) fn ask(self: &Arc<Self>, asked: CallAsked) -> Result<Receipt, WorkerFault> {
        let CallAsked { model, urgency, units, work } = asked;
        let now = self.shared.clock.now();
        let id = {
            let mut held = locked(&self.shared.held);
            if let Some(fault) = &held.broken {
                return Err(call_fault(fault));
            }
            if held.asked.len() >= MOST_PENDING {
                return Err(WorkerFault::Crowded);
            }
            if !held.owing() {
                held.heard = now;
            }
            let id = held.next;
            held.next = id.saturating_add(1);
            held.models.entry(model).and_modify(|heard| heard.send(urgency, units, now));
            let slot = CallSlot { model, sent: now, bulk: urgency == Urgency::Bulk, units, answer: None, bell: None };
            held.asked.insert(id, slot);
            id
        };
        let receipt = Receipt { link: Arc::clone(self), id };
        self.shared.tell(&EngineAsk::Call(ModelCall {
            head: CallHead { id, model, search: urgency == Urgency::Search },
            work,
        }))?;
        Ok(receipt)
    }

    pub(crate) fn owe(&self, model: u32, owed: WorkOwed) {
        let fresh = {
            let mut held = locked(&self.shared.held);
            let Some(heard) = held.models.get_mut(&model) else { return };
            let same =
                heard.owed.is_some_and(|told| told.units == owed.units && told.worth.to_bits() == owed.worth.to_bits());
            heard.owed = Some(owed);
            !same
        };
        if fresh {
            let WorkOwed { units, worth, head, waited, .. } = owed;
            let waits = WorkWaits { model, units, worth, head, waited_ms: millis(waited) };
            drop(self.shared.tell(&EngineAsk::Waits(waits)));
        }
    }

    pub(crate) fn say(&self, ask: &EngineAsk) {
        drop(self.shared.tell(ask));
    }

    pub(crate) fn state(&self) -> Result<MachineState, WorkerFault> {
        let mine = ask_state(self)?;
        let asked = self.shared.clock.now();
        let pending = |held: &mut LinkHeld| held.states.since(mine).is_none() && held.broken.is_none();
        let mut held = locked(&self.shared.held);
        loop {
            if let Some(state) = held.states.since(mine) {
                return Ok(state);
            }
            if silent(asked.max(held.heard), self.shared.clock.now()) {
                held.broken.get_or_insert_with(no_sign);
            }
            if let Some(fault) = &held.broken {
                return Err(fault.clone());
            }
            held = awaited(&self.shared.changed, held, SIGN_EVERY, pending);
        }
    }
}

impl Drop for AgentLink {
    fn drop(&mut self) {
        if locked(&self.shared.held).broken.is_none() {
            drop(self.shared.tell(&EngineAsk::Bye));
        }
        (self.hang_up)();
    }
}

pub(crate) struct Receipt {
    link: Arc<AgentLink>,
    id: u64,
}

impl Receipt {
    pub(crate) fn asked(&self) -> Arc<AgentLink> {
        Arc::clone(&self.link)
    }

    pub(crate) fn ring(&self, bell: &Bell) {
        let mut held = locked(&self.link.shared.held);
        held.asked.entry(self.id).and_modify(|slot| slot.bell = Some(Arc::clone(bell)));
        held.ring();
    }

    pub(crate) fn arrived(&self, patience: std::time::Duration) -> bool {
        let shared = &self.link.shared;
        let mut held = awaited(&shared.changed, locked(&shared.held), patience, |held| held.waits(self.id));
        held.outlast(shared.clock.now());
        !held.waits(self.id)
    }

    pub(crate) fn in_time(&self) -> Result<(), WorkerFault> {
        let shared = &self.link.shared;
        let long = loads_long(&locked(&shared.held), self.id, shared.clock.now());
        if long { Err(WorkerFault::NotNow(LOADS_LONG.to_owned())) } else { Ok(()) }
    }

    pub(crate) fn answer(self) -> Result<AnswerWork, WorkerFault> {
        let shared = &self.link.shared;
        loop {
            let mut held = awaited(&shared.changed, locked(&shared.held), SIGN_EVERY, |held| held.waits(self.id));
            held.outlast(shared.clock.now());
            if let Some(answer) = held.taken(self.id) {
                return answer;
            }
        }
    }
}

impl Drop for Receipt {
    fn drop(&mut self) {
        let shared = &self.link.shared;
        let unanswered = {
            let mut held = locked(&shared.held);
            let owed = held.waits(self.id);
            if owed {
                let now = shared.clock.now();
                held.settle(self.id, Err(WorkerFault::Ended(GONE.to_owned())), now);
            }
            held.asked.remove(&self.id);
            owed
        };
        if unanswered {
            drop(shared.tell(&EngineAsk::Withdraw { id: self.id }));
        }
    }
}
