use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::{Clock, Moment};
use sift_plan::hung::{WORKER_SILENT, silent};
use sift_proto::agent::MachineState;
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_sched::pool::{Task, unbroken};

use crate::fault::WorkerFault;
use crate::link::{AgentLink, Joining, MOST_USED, ModelUsed, Wires};
use crate::role::WorkOwed;

pub const MOST_AGENTS: usize = 16;
pub const MOST_OWING: usize = 64;
pub const JOIN_WAIT: Duration = WORKER_SILENT.saturating_mul(4);
const BEING_JOINED: &str = "the agent is being joined: the next call finds it";
const JOIN_UNSTARTED: &str = "no thread could be started to join the agent";
pub(crate) const NO_AGENT: &str = "no agent runs the models: name one in the settings, or let sift start its own";

pub type Starting = Arc<dyn Fn(String, Task) -> std::io::Result<()> + Send + Sync>;
pub type Joiner = Box<dyn Fn() -> Result<Reached, WorkerFault> + Send + Sync>;

pub struct Reached {
    pub wires: Wires,
    pub token: String,
}

pub struct AgentSite {
    pub name: String,
    pub join: Joiner,
}

enum LinkState {
    Out,
    Joining,
    In(Arc<AgentLink>),
    Failed { fault: WorkerFault, at: Moment },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum JoinedBy {
    Caller,
    Another,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Joins {
    Aside,
    Awaited,
}

enum SeatClaim {
    Linked(Arc<AgentLink>),
    Away(WorkerFault),
    Due,
    Joining,
}

struct AgentSeat {
    site: AgentSite,
    link: Mutex<LinkState>,
    settled: Condvar,
}

pub struct AgentsMade {
    pub sites: Vec<AgentSite>,
    pub uses: Vec<ModelUsed>,
    pub engine: String,
    pub clock: Arc<dyn Clock>,
    pub starting: Starting,
    pub join_wait: Duration,
}

pub struct Agents {
    seats: Vec<Arc<AgentSeat>>,
    uses: Vec<ModelUsed>,
    engine: String,
    clock: Arc<dyn Clock>,
    starting: Starting,
    join_wait: Duration,
    pub(crate) owed: OwedWork,
    busy: Mutex<bool>,
    sought: Mutex<Option<SoughtAt>>,
    own: Weak<Self>,
}

struct SoughtAt {
    models: Vec<u32>,
    at: Moment,
}

impl SoughtAt {
    fn of(models: &[u32], at: Moment) -> Self {
        let mut sought = Self { models: models.to_vec(), at };
        sought.models.truncate(MOST_USED);
        sought
    }

    fn ask(&self) -> EngineAsk {
        EngineAsk::Sought { models: self.models.clone() }
    }
}

pub struct AgentState {
    pub name: String,
    pub state: Result<MachineState, WorkerFault>,
}

#[derive(Clone)]
pub(crate) struct AgentAway {
    pub(crate) agent: String,
    pub(crate) fault: WorkerFault,
}

impl AgentAway {
    pub(crate) fn told(&self) -> String {
        format!("{}: {}", self.agent, self.fault)
    }
}

pub(crate) type LinkTried = Result<Arc<AgentLink>, AgentAway>;

#[derive(Default)]
struct PassesOwing {
    passes: BTreeMap<u64, WorkOwed>,
}

impl PassesOwing {
    fn take(&mut self, owed: WorkOwed) {
        if owed.units == 0 {
            self.passes.remove(&owed.by);
        } else if self.passes.len() < MOST_OWING || self.passes.contains_key(&owed.by) {
            self.passes.insert(owed.by, owed);
        }
    }

    fn summed(&self) -> WorkOwed {
        let owing = || self.passes.values();
        let units = owing().map(|owed| owed.units).fold(0, u64::saturating_add);
        let worth: f64 = owing().map(|owed| owed.worth).sum();
        let head = owing().map(|owed| owed.head).fold(0.0, f64::max);
        let waited = owing().map(|owed| owed.waited).max().unwrap_or_default();
        WorkOwed { units, worth, head, waited, by: 0 }
    }
}

#[derive(Default)]
pub(crate) struct OwedWork {
    models: Mutex<[PassesOwing; MOST_USED]>,
    telling: Mutex<()>,
}

impl OwedWork {
    pub(crate) fn backlog(&self, model: u32) -> u64 {
        let at = usize::try_from(model.saturating_sub(1)).unwrap_or(usize::MAX);
        locked(&self.models).get(at).map_or(0, |owing| owing.summed().units)
    }

    fn take(&self, model: u32, owed: WorkOwed) -> Option<WorkOwed> {
        let at = usize::try_from(model.saturating_sub(1)).unwrap_or(usize::MAX);
        let mut models = locked(&self.models);
        let owing = models.get_mut(at)?;
        owing.take(owed);
        Some(owing.summed())
    }
}

impl AgentSeat {
    fn reach(&self, agents: &Agents) -> Result<Arc<AgentLink>, WorkerFault> {
        let Reached { wires, token } = (self.site.join)()?;
        let joining = Joining {
            token: &token,
            engine: &agents.engine,
            uses: &agents.uses,
            clock: &agents.clock,
            spawn: agents.starting.as_ref(),
        };
        AgentLink::joined(wires, &joining).map(Arc::new)
    }

    fn settle(&self, state: LinkState) {
        *locked(&self.link) = state;
        self.settled.notify_all();
    }

    fn join(&self, agents: &Agents) -> LinkTried {
        let reached = unbroken(|| self.reach(agents)).unwrap_or_else(|lost| Err(WorkerFault::Ended(lost.to_string())));
        let now = agents.clock.now();
        match reached {
            Ok(link) => {
                self.welcome(agents, &link, now);
                Ok(link)
            }
            Err(fault) => {
                self.settle(LinkState::Failed { fault: fault.clone(), at: now });
                Err(self.away(fault))
            }
        }
    }

    fn welcome(&self, agents: &Agents, link: &Arc<AgentLink>, now: Moment) {
        let sought = locked(&agents.sought);
        self.settle(LinkState::In(Arc::clone(link)));
        let busy = locked(&agents.busy);
        if *busy {
            link.say(&EngineAsk::Works { busy: true });
        }
        drop(busy);
        if let Some(fresh) = sought.as_ref().filter(|sought| now.since(sought.at) < agents.join_wait) {
            link.say(&fresh.ask());
        }
    }

    fn join_aside(self: &Arc<Self>, agents: &Agents) {
        let (seat, own) = (Arc::clone(self), Weak::clone(&agents.own));
        let joining = move || match own.upgrade() {
            Some(held) => drop(seat.join(&held)),
            None => seat.settle(LinkState::Out),
        };
        let started = (agents.starting)("sift-agent-join".to_owned(), Box::new(joining));
        if let Err(error) = started {
            let fault = WorkerFault::Ended(format!("{JOIN_UNSTARTED}: {error}"));
            self.settle(LinkState::Failed { fault, at: agents.clock.now() });
        }
    }

    fn joined(&self) -> Option<Arc<AgentLink>> {
        match &*locked(&self.link) {
            LinkState::In(link) if link.broken().is_none() => Some(Arc::clone(link)),
            LinkState::In(_) | LinkState::Failed { .. } | LinkState::Joining | LinkState::Out => None,
        }
    }

    fn away(&self, fault: WorkerFault) -> AgentAway {
        AgentAway { agent: self.site.name.clone(), fault }
    }

    fn claim(&self, now: Moment) -> SeatClaim {
        let mut state = locked(&self.link);
        match &*state {
            LinkState::In(link) if link.broken().is_none() => return SeatClaim::Linked(Arc::clone(link)),
            LinkState::Failed { fault, at } if !silent(*at, now) => return SeatClaim::Away(fault.clone()),
            LinkState::Joining => return SeatClaim::Joining,
            LinkState::In(_) | LinkState::Failed { .. } | LinkState::Out => {}
        }
        *state = LinkState::Joining;
        SeatClaim::Due
    }

    fn await_join(&self, most: Duration) -> LinkTried {
        let joining = |state: &mut LinkState| matches!(state, LinkState::Joining);
        let state = awaited(&self.settled, locked(&self.link), most, joining);
        match &*state {
            LinkState::In(link) => Ok(Arc::clone(link)),
            LinkState::Failed { fault, .. } => Err(self.away(fault.clone())),
            LinkState::Joining | LinkState::Out => Err(self.away(WorkerFault::Unreachable(BEING_JOINED.to_owned()))),
        }
    }

    fn tried(self: &Arc<Self>, agents: &Agents, claimed: SeatClaim, by: JoinedBy) -> LinkTried {
        let aside = || Err(self.away(WorkerFault::Unreachable(BEING_JOINED.to_owned())));
        match (claimed, by) {
            (SeatClaim::Linked(link), _) => Ok(link),
            (SeatClaim::Away(fault), _) => Err(self.away(fault)),
            (SeatClaim::Due, JoinedBy::Another) => {
                self.join_aside(agents);
                aside()
            }
            (SeatClaim::Due, JoinedBy::Caller) => self.join(agents),
            (SeatClaim::Joining, JoinedBy::Another) => aside(),
            (SeatClaim::Joining, JoinedBy::Caller) => self.await_join(agents.join_wait),
        }
    }
}

pub fn name_models(agents: &Agents) {
    for (at, ModelUsed { package, beside }) in agents.uses.iter().enumerate() {
        let model = u32::try_from(at).map_or(u32::MAX, |at| at.saturating_add(1));
        agents.say(&EngineAsk::Uses { model, package: package.clone(), beside: beside.clone() });
    }
}

pub(crate) fn seat_names(agents: &Agents) -> impl Iterator<Item = &str> {
    agents.seats.iter().map(|seat| seat.site.name.as_str())
}

impl Agents {
    #[must_use]
    pub fn new(made: AgentsMade) -> Arc<Self> {
        let AgentsMade { mut sites, mut uses, engine, clock, starting, join_wait } = made;
        sites.truncate(MOST_AGENTS);
        uses.truncate(MOST_USED);
        let seat = |site| Arc::new(AgentSeat { site, link: Mutex::new(LinkState::Out), settled: Condvar::new() });
        let seats = sites.into_iter().map(seat).collect();
        Arc::new_cyclic(|own| Self {
            seats,
            uses,
            engine,
            clock,
            starting,
            join_wait,
            owed: OwedWork::default(),
            busy: Mutex::new(false),
            sought: Mutex::new(None),
            own: Weak::clone(own),
        })
    }

    #[must_use]
    pub fn model(&self, package: &PackageAt) -> Option<u32> {
        let at = self.uses.iter().position(|used| used.package == *package)?;
        u32::try_from(at).ok().map(|at| at.saturating_add(1))
    }

    pub(crate) fn links(&self, joins: Joins) -> Vec<LinkTried> {
        let now = self.clock.now();
        let found: Vec<SeatClaim> = self.seats.iter().map(|seat| seat.claim(now)).collect();
        let linked = found.iter().any(|claimed| matches!(claimed, SeatClaim::Linked(_)));
        let aside = joins == Joins::Aside;
        let mut by = if linked && aside { JoinedBy::Another } else { JoinedBy::Caller };
        let mut tried = Vec::with_capacity(found.len());
        for (seat, claimed) in self.seats.iter().zip(found) {
            let one = seat.tried(self, claimed, by);
            if one.is_ok() && aside {
                by = JoinedBy::Another;
            }
            tried.push(one);
        }
        tried
    }

    pub(crate) fn may_serve(&self, model: u32) -> bool {
        let now = self.clock.now();
        let hopeful = |seat: &Arc<AgentSeat>| match &*locked(&seat.link) {
            LinkState::Joining | LinkState::Out => true,
            LinkState::Failed { at, .. } => silent(*at, now),
            LinkState::In(link) => link.broken().is_some() || link.unable(model).is_none(),
        };
        self.seats.iter().any(hopeful)
    }

    pub(crate) fn owe(&self, model: u32, owed: WorkOwed) {
        let _telling = locked(&self.owed.telling);
        let Some(all) = self.owed.take(model, owed) else { return };
        for link in self.links(Joins::Aside).into_iter().flatten() {
            link.owe(model, all);
        }
    }

    pub(crate) fn say(&self, ask: &EngineAsk) {
        for link in self.seats.iter().filter_map(|seat| seat.joined()) {
            link.say(ask);
        }
    }

    pub fn begin(&self) {
        let mut busy = locked(&self.busy);
        if !std::mem::replace(&mut *busy, true) {
            self.say(&EngineAsk::Works { busy: true });
        }
    }

    pub fn rest(&self, idle: impl FnOnce() -> bool) {
        let mut busy = locked(&self.busy);
        if *busy && idle() {
            *busy = false;
            self.say(&EngineAsk::Works { busy: false });
        }
    }

    pub fn seek(&self, models: &[u32]) {
        let fresh = SoughtAt::of(models, self.clock.now());
        let ask = fresh.ask();
        let before: Vec<Arc<AgentLink>> = {
            let mut sought = locked(&self.sought);
            *sought = Some(fresh);
            self.seats.iter().filter_map(|seat| seat.joined()).collect()
        };
        let joined_before = |link: &Arc<AgentLink>| before.iter().any(|one| Arc::ptr_eq(one, link));
        for link in self.links(Joins::Aside).into_iter().flatten().filter(joined_before) {
            link.say(&ask);
        }
    }

    #[must_use]
    pub fn states(&self) -> Vec<AgentState> {
        let state = |(seat, link): (&Arc<AgentSeat>, LinkTried)| AgentState {
            name: seat.site.name.clone(),
            state: link.map_err(|away| away.fault).and_then(|link| link.state()),
        };
        self.seats.iter().zip(self.links(Joins::Awaited)).map(state).collect()
    }
}
