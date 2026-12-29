use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::{Clock, Moment};
use sift_plan::hung::{WORKER_SILENT, silent};
use sift_proto::agent::MachineState;
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_sched::pool::{Task, unbroken};

use crate::fault::{Absence, WorkerFault};
use crate::link::{AgentLink, AgentPlace, JoinLost, Joining, LinkMade, MOST_USED, ModelUsed, Wires, ask_state};
use crate::owed::OwedWork;
use crate::role::WorkOwed;
use crate::wishes::SoughtAt;

pub const MOST_AGENTS: usize = 16;
pub const JOIN_WAIT: Duration = WORKER_SILENT.saturating_mul(4);
const JOIN_UNSTARTED: &str = "no thread could be started to join the agent";
const BEING_JOINED: &str = "the agent is being joined: the next call finds it";

pub type Starting = Arc<dyn Fn(String, Task) -> std::io::Result<()> + Send + Sync>;
pub type Joiner = Box<dyn Fn() -> Result<Reached, WorkerFault> + Send + Sync>;

pub struct Reached {
    pub wires: Wires,
    pub token: String,
}

pub struct AgentSite {
    pub name: String,
    pub place: AgentPlace,
    pub join: Joiner,
}

pub struct AgentState {
    pub name: String,
    pub state: Result<MachineState, WorkerFault>,
    pub absence: Option<Absence>,
}

#[derive(Clone)]
pub(crate) struct AgentAway {
    pub(crate) agent: String,
    pub(crate) fault: WorkerFault,
    pub(crate) absence: Absence,
}

pub(crate) type LinkTried = Result<Arc<AgentLink>, AgentAway>;

enum LinkState {
    Out,
    Joining(Option<AgentAway>),
    In(Arc<AgentLink>),
    Failed { away: AgentAway, at: Moment },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum JoinedBy {
    Caller,
    Another,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Joins {
    Aside,
    AwaitedFirst,
    AwaitedAll,
}

enum SeatClaim {
    Linked(Arc<AgentLink>),
    Away(AgentAway),
    Due(Option<AgentAway>),
    Joining(Option<AgentAway>),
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
    joined: AtomicU64,
    own: Weak<Self>,
}

impl AgentSeat {
    fn reach(&self, agents: &Agents) -> Result<Arc<AgentLink>, JoinLost> {
        let Reached { wires, token } = (self.site.join)().map_err(JoinLost::There)?;
        let number = agents.joined.fetch_add(1, Ordering::SeqCst);
        let joining = Joining {
            token: &token,
            engine: &agents.engine,
            uses: &agents.uses,
            clock: &agents.clock,
            spawn: agents.starting.as_ref(),
            made: LinkMade { agent: self.site.name.clone(), place: self.site.place, number },
        };
        AgentLink::joined(wires, &joining).map(Arc::new)
    }

    fn settle(&self, state: LinkState) {
        *locked(&self.link) = state;
        self.settled.notify_all();
    }

    fn join(&self, agents: &Agents) -> LinkTried {
        let reached = unbroken(|| self.reach(agents)).unwrap_or_else(|lost| Err(JoinLost::Here(lost.to_string())));
        let now = agents.clock.now();
        match reached {
            Ok(link) => {
                self.welcome(agents, &link, now);
                Ok(link)
            }
            Err(lost) => {
                let away = away(&self.site, lost);
                self.settle(LinkState::Failed { away: away.clone(), at: now });
                Err(away)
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
            let joined: Vec<Arc<AgentLink>> = known_links(agents).into_iter().flatten().collect();
            fresh.tell(link, &joined);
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
            let away = away(&self.site, JoinLost::Here(format!("{JOIN_UNSTARTED}: {error}")));
            self.settle(LinkState::Failed { away, at: agents.clock.now() });
        }
    }

    fn known(&self) -> LinkTried {
        known_of(self, &locked(&self.link))
    }

    fn claim(&self, now: Moment) -> SeatClaim {
        let mut state = locked(&self.link);
        let lost = match &*state {
            LinkState::In(link) => match link.broken() {
                None => return SeatClaim::Linked(Arc::clone(link)),
                Some(fault) => Some(away(&self.site, JoinLost::There(fault))),
            },
            LinkState::Failed { away, at } if !silent(*at, now) => return SeatClaim::Away(away.clone()),
            LinkState::Failed { away, .. } => Some(away.clone()),
            LinkState::Joining(lost) => return SeatClaim::Joining(lost.clone()),
            LinkState::Out => None,
        };
        let lost = lost.filter(|away| away.absence.mends_itself());
        *state = LinkState::Joining(lost.clone());
        SeatClaim::Due(lost)
    }

    fn await_join(&self, most: Duration) -> LinkTried {
        let joining = |state: &mut LinkState| matches!(state, LinkState::Joining(_));
        known_of(self, &awaited(&self.settled, locked(&self.link), most, joining))
    }

    fn tried(self: &Arc<Self>, agents: &Agents, claimed: SeatClaim, by: JoinedBy) -> LinkTried {
        match (claimed, by) {
            (SeatClaim::Linked(link), _) => Ok(link),
            (SeatClaim::Away(away), _) => Err(away),
            (SeatClaim::Due(lost), JoinedBy::Another) => {
                self.join_aside(agents);
                Err(being_joined(self, lost))
            }
            (SeatClaim::Due(_), JoinedBy::Caller) => self.join(agents),
            (SeatClaim::Joining(lost), JoinedBy::Another) => Err(being_joined(self, lost)),
            (SeatClaim::Joining(_), JoinedBy::Caller) => self.await_join(agents.join_wait),
        }
    }
}

fn away(site: &AgentSite, lost: JoinLost) -> AgentAway {
    let mending = |absence| if site.place == AgentPlace::Elsewhere { absence } else { Absence::Settled };
    let (fault, absence) = match lost {
        JoinLost::Here(why) => (WorkerFault::Ended(why), mending(Absence::Hindered)),
        JoinLost::There(fault @ WorkerFault::Refused(_)) => (fault, Absence::Settled),
        JoinLost::There(fault @ WorkerFault::NotNow(_)) => (fault, Absence::PutOff),
        JoinLost::There(fault) => (fault, mending(Absence::Silent)),
    };
    AgentAway { agent: site.name.clone(), fault, absence }
}

fn being_joined(seat: &AgentSeat, lost: Option<AgentAway>) -> AgentAway {
    lost.unwrap_or_else(|| AgentAway {
        agent: seat.site.name.clone(),
        fault: WorkerFault::Unreachable(BEING_JOINED.to_owned()),
        absence: Absence::Unsettled,
    })
}

fn known_of(seat: &AgentSeat, state: &LinkState) -> LinkTried {
    match state {
        LinkState::In(link) => {
            let lost = |fault| Err(away(&seat.site, JoinLost::There(fault)));
            link.broken().map_or_else(|| Ok(Arc::clone(link)), lost)
        }
        LinkState::Failed { away, .. } => Err(away.clone()),
        LinkState::Joining(lost) => Err(being_joined(seat, lost.clone())),
        LinkState::Out => Err(being_joined(seat, None)),
    }
}

pub fn name_models(agents: &Agents) {
    for (at, ModelUsed { package, beside }) in agents.uses.iter().enumerate() {
        let model = u32::try_from(at).map_or(u32::MAX, |at| at.saturating_add(1));
        agents.say(&EngineAsk::Uses { model, package: package.clone(), beside: beside.clone() });
    }
}

pub(crate) fn known_links(agents: &Agents) -> Vec<LinkTried> {
    agents.seats.iter().map(|seat| seat.known()).collect()
}

pub fn rejoin(agents: &Agents) {
    let now = agents.clock.now();
    let lost = |seat: &&Arc<AgentSeat>| seat.known().is_err_and(|away| away.absence.mends_itself());
    for seat in agents.seats.iter().filter(lost) {
        if matches!(seat.claim(now), SeatClaim::Due(_)) {
            seat.join_aside(agents);
        }
    }
}

pub fn look_again(agents: &Agents) {
    for link in known_links(agents).into_iter().flatten() {
        drop(ask_state(&link));
    }
}

pub(crate) fn may_come(agents: &Agents) -> bool {
    let now = agents.clock.now();
    let coming = |seat: &Arc<AgentSeat>| match &*locked(&seat.link) {
        LinkState::Out | LinkState::Joining(None) => true,
        LinkState::Joining(Some(_)) => false,
        LinkState::Failed { away, at } => silent(*at, now) && !away.absence.mends_itself(),
        LinkState::In(link) => link.broken().is_some() && seat.site.place == AgentPlace::Here,
    };
    agents.seats.iter().any(coming)
}

fn state_of(seat: &AgentSeat, link: LinkTried) -> AgentState {
    let asked = link.and_then(|link| link.state().map_err(|fault| away(&seat.site, JoinLost::There(fault))));
    let absence = asked.as_ref().err().map(|away| away.absence);
    AgentState { name: seat.site.name.clone(), state: asked.map_err(|away| away.fault), absence }
}

#[must_use]
pub fn states_known(agents: &Agents) -> Vec<AgentState> {
    let settled = |link: &LinkTried| link.as_ref().err().is_none_or(|away| away.absence != Absence::Unsettled);
    let known = agents.seats.iter().map(|seat| (seat, seat.known())).filter(|(_, link)| settled(link));
    known.map(|(seat, link)| state_of(seat, link)).collect()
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
            joined: AtomicU64::new(1),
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
            let lost = matches!(claimed, SeatClaim::Due(Some(_)) | SeatClaim::Joining(Some(_)));
            let one =
                seat.tried(self, claimed, if lost && joins != Joins::AwaitedAll { JoinedBy::Another } else { by });
            if one.is_ok() && aside {
                by = JoinedBy::Another;
            }
            tried.push(one);
        }
        tried
    }

    pub(crate) fn owe(&self, model: u32, owed: WorkOwed) {
        let _telling = locked(&self.owed.telling);
        let Some(all) = self.owed.take(model, owed) else { return };
        for link in self.links(Joins::Aside).into_iter().flatten() {
            link.owe(model, all);
        }
    }

    pub(crate) fn say(&self, ask: &EngineAsk) {
        for link in known_links(self).into_iter().flatten() {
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
        let before: Vec<LinkTried> = {
            let mut sought = locked(&self.sought);
            *sought = Some(fresh.clone());
            known_links(self)
        };
        let joined: Vec<Arc<AgentLink>> = self.links(Joins::Aside).into_iter().flatten().collect();
        let joined_before = |link: &&Arc<AgentLink>| before.iter().flatten().any(|one| Arc::ptr_eq(one, link));
        for link in joined.iter().filter(joined_before) {
            fresh.tell(link, &joined);
        }
    }

    #[must_use]
    pub fn states(&self) -> Vec<AgentState> {
        self.seats.iter().zip(self.links(Joins::AwaitedAll)).map(|(seat, link)| state_of(seat, link)).collect()
    }
}
