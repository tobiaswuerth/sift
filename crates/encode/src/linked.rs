use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Moment, spanned};
use sift_plan::hung::{LoadSeen, WORKER_SILENT, runs_long, silent};
use sift_plan::measure::Clocked;
use sift_proto::agent::{AgentSign, AgentTold, HostingStands, MachineState};
use sift_proto::calls::AnswerWork;
use sift_proto::worker::ModelFacts;

use crate::fault::WorkerFault;
use crate::role::{Bell, CallShape, Urgency, WorkOwed};

pub const FIRST_SHAPE: CallShape = CallShape::of(1, 1);
const FIRST_AHEAD: u32 = 1;
pub(crate) const GONE: &str = "the connection to the agent ended";

pub(crate) fn no_sign() -> WorkerFault {
    WorkerFault::Ended(format!("the agent gave no sign for {}", spanned(WORKER_SILENT)))
}

pub(crate) struct CallSlot {
    pub(crate) model: u32,
    pub(crate) sent: Moment,
    pub(crate) bulk: bool,
    pub(crate) units: u64,
    pub(crate) answer: Option<Result<AnswerWork, WorkerFault>>,
    pub(crate) bell: Option<Bell>,
}

pub(crate) struct ModelHeard {
    package: ContentHash,
    pub(crate) shape: CallShape,
    pub(crate) ahead: u32,
    pub(crate) sent: u32,
    pub(crate) outstanding: u64,
    pub(crate) stands: bool,
    pub(crate) pace: Clocked,
    pub(crate) since: Moment,
    pub(crate) owed: Option<WorkOwed>,
    pub(crate) unable: Option<UnableSince>,
    pub(crate) load: Option<LoadSeen>,
}

fn see_loads(models: &mut BTreeMap<u32, ModelHeard>, told: &AgentTold) {
    let AgentTold::Sign(sign) = told else { return };
    for (model, heard) in models {
        heard.see(load_seen(sign, *model));
    }
}

fn load_seen(sign: &AgentSign, model: u32) -> Option<LoadSeen> {
    let told = sign.loading.iter().find(|one| one.model == model)?;
    Some(LoadSeen { spent: Duration::from_millis(told.spent_ms), usual: Duration::from_millis(told.usual_ms) })
}

pub(crate) struct UnableSince {
    pub(crate) reason: String,
    pub(crate) at: Moment,
}

impl ModelHeard {
    const fn see(&mut self, load: Option<LoadSeen>) {
        self.stands &= load.is_none();
        self.load = load;
    }

    fn look(&mut self, state: &MachineState) {
        let lies = |package: ContentHash, stands| package == self.package && stands == HostingStands::In;
        self.stands = state.hostings.iter().any(|hosting| lies(hosting.package, hosting.stands));
    }

    pub(crate) fn new(package: ContentHash, now: Moment) -> Self {
        Self {
            package,
            shape: FIRST_SHAPE,
            ahead: FIRST_AHEAD,
            sent: 0,
            outstanding: 0,
            stands: false,
            pace: Clocked::guessed(0.0),
            since: now,
            owed: None,
            unable: None,
            load: None,
        }
    }

    pub(crate) const fn send(&mut self, urgency: Urgency, units: u64, now: Moment) {
        if self.sent == 0 {
            self.since = now;
        }
        if matches!(urgency, Urgency::Bulk) {
            self.sent = self.sent.saturating_add(1);
            self.outstanding = self.outstanding.saturating_add(units);
        }
    }

    pub(crate) fn land(&mut self, slot: &CallSlot, now: Moment) {
        if slot.bulk {
            self.sent = self.sent.saturating_sub(1);
            self.outstanding = self.outstanding.saturating_sub(slot.units);
        }
        if slot.units > 0 && matches!(slot.answer, Some(Ok(_))) {
            self.pace.take(slot.units, now.since(self.since).as_secs_f64());
        }
        self.since = now;
    }
}

pub(crate) struct LinkHeld {
    pub(crate) next: u64,
    pub(crate) asked: HashMap<u64, CallSlot>,
    pub(crate) models: BTreeMap<u32, ModelHeard>,
    pub(crate) heard: Moment,
    pub(crate) joined: Option<u32>,
    pub(crate) broken: Option<WorkerFault>,
    pub(crate) states: StatesHeard,
}

#[derive(Default)]
pub(crate) struct StatesHeard {
    asked: u64,
    told: u64,
    last: Option<MachineState>,
}

impl StatesHeard {
    pub(crate) const fn ask(&mut self) -> u64 {
        self.asked = self.asked.saturating_add(1);
        self.asked
    }

    fn take(&mut self, state: MachineState) {
        self.told = self.told.saturating_add(1);
        self.last = Some(state);
    }

    pub(crate) fn since(&self, asked: u64) -> Option<MachineState> {
        self.last.clone().filter(|_| self.told >= asked)
    }
}

pub(crate) struct CallFault {
    pub(crate) fault: WorkerFault,
    pub(crate) with_link: bool,
}

pub(crate) const fn unbroken(fault: WorkerFault) -> CallFault {
    CallFault { fault, with_link: false }
}

pub(crate) fn with_link(broken: &WorkerFault) -> CallFault {
    CallFault { fault: call_fault(broken), with_link: matches!(broken, WorkerFault::Ended(_)) }
}

pub(crate) fn call_fault(broken: &WorkerFault) -> WorkerFault {
    match broken {
        WorkerFault::Refused(reason) => WorkerFault::Unserved(reason.clone()),
        WorkerFault::Unreachable(_)
        | WorkerFault::Unserved(_)
        | WorkerFault::Ended(_)
        | WorkerFault::Crowded
        | WorkerFault::NotNow(_)
        | WorkerFault::Lost(_) => broken.clone(),
    }
}

pub(crate) fn loads_long(held: &LinkHeld, id: u64, now: Moment) -> bool {
    let Some(slot) = held.asked.get(&id).filter(|slot| slot.answer.is_none()) else { return false };
    let Some(heard) = held.models.get(&slot.model).filter(|heard| !heard.stands) else { return false };
    runs_long(heard.load, now.since(slot.sent))
}

impl LinkHeld {
    pub(crate) fn waits(&self, id: u64) -> bool {
        self.broken.is_none() && self.asked.get(&id).is_some_and(|slot| slot.answer.is_none())
    }

    pub(crate) fn ring(&mut self) {
        let broken = self.broken.is_some();
        for slot in self.asked.values_mut().filter(|slot| broken || slot.answer.is_some()) {
            if let Some(bell) = slot.bell.take() {
                bell();
            }
        }
    }

    pub(crate) fn owing(&self) -> bool {
        self.asked.values().any(|slot| slot.answer.is_none())
    }

    pub(crate) fn outlast(&mut self, now: Moment) {
        if self.owing() && silent(self.heard, now) {
            self.broken.get_or_insert_with(no_sign);
        }
    }

    pub(crate) fn taken(&mut self, id: u64) -> Option<Result<AnswerWork, CallFault>> {
        let answered = self.asked.get(&id).is_none_or(|slot| slot.answer.is_some());
        if !answered && self.broken.is_none() {
            return None;
        }
        let own = self.asked.remove(&id).and_then(|slot| slot.answer);
        let ended = || self.broken.as_ref().map_or_else(|| unbroken(WorkerFault::Ended(GONE.to_owned())), with_link);
        Some(own.map_or_else(|| Err(ended()), |answer| answer.map_err(unbroken)))
    }

    pub(crate) fn settle(&mut self, id: u64, answer: Result<AnswerWork, WorkerFault>, now: Moment) {
        let Some(slot) = self.asked.get_mut(&id).filter(|slot| slot.answer.is_none()) else { return };
        slot.answer = Some(answer);
        self.models.entry(slot.model).and_modify(|model| model.land(slot, now));
    }

    pub(crate) fn fail(&mut self, model: u32, reason: &str, now: Moment) {
        let owed: Vec<u64> = self
            .asked
            .iter()
            .filter(|(_, slot)| slot.model == model && slot.answer.is_none())
            .map(|(id, _)| *id)
            .collect();
        for id in owed {
            self.settle(id, Err(WorkerFault::Ended(reason.to_owned())), now);
        }
        if let Some(heard) = self.models.get_mut(&model) {
            heard.stands = false;
        }
    }

    pub(crate) fn file(&mut self, told: AgentTold, now: Moment) {
        self.heard = now;
        match told {
            AgentTold::Facts { model, facts, size, ahead } => self.stand(model, &facts, size, ahead),
            AgentTold::Answer(answer) => self.settle(answer.id, Ok(answer.work), now),
            AgentTold::Refused { call: 0, reason } => self.broken = Some(WorkerFault::Refused(reason)),
            AgentTold::Refused { call, reason } => self.settle(call, Err(WorkerFault::Refused(reason)), now),
            AgentTold::Failed { call: 0, model: 0, reason } => self.broken = Some(WorkerFault::Ended(reason)),
            AgentTold::Failed { call: 0, model, reason } => self.fail(model, &reason, now),
            AgentTold::Failed { call, reason, .. } => self.settle(call, Err(WorkerFault::Ended(reason)), now),
            aside @ (AgentTold::State(_)
            | AgentTold::Joined { .. }
            | AgentTold::Sign(_)
            | AgentTold::Crowded { .. }
            | AgentTold::NotNow { .. }
            | AgentTold::Unable { .. }) => self.file_aside(aside, now),
        }
    }

    fn file_aside(&mut self, told: AgentTold, now: Moment) {
        match told {
            AgentTold::State(state) => {
                self.models.values_mut().for_each(|heard| heard.look(&state));
                self.states.take(state);
            }
            AgentTold::Joined { version, .. } => self.joined = Some(version),
            AgentTold::Crowded { call } => self.settle(call, Err(WorkerFault::Crowded), now),
            AgentTold::NotNow { call: 0, reason } => self.broken = Some(WorkerFault::NotNow(reason)),
            AgentTold::NotNow { call, reason } => self.settle(call, Err(WorkerFault::NotNow(reason)), now),
            AgentTold::Unable { call, model, reason } => {
                if let Some(heard) = self.models.get_mut(&model) {
                    heard.unable = Some(UnableSince { reason: reason.clone(), at: now });
                }
                self.settle(call, Err(WorkerFault::Unserved(reason)), now);
            }
            rest @ (AgentTold::Sign(_)
            | AgentTold::Facts { .. }
            | AgentTold::Answer(_)
            | AgentTold::Refused { .. }
            | AgentTold::Failed { .. }) => see_loads(&mut self.models, &rest),
        }
    }

    pub(crate) fn stand(&mut self, model: u32, facts: &ModelFacts, size: u64, ahead: u32) {
        let Some(heard) = self.models.get_mut(&model) else { return };
        heard.shape = CallShape { size: size.max(1), rows: facts.most_rows.max(1), lengths: facts.lengths };
        heard.ahead = ahead.max(1);
        heard.stands = true;
        heard.unable = None;
    }
}
