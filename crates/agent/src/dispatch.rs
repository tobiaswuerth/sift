use sift_core::time::Moment;
use sift_plan::backlog::Backlog;
use sift_plan::hosting::{DeviceId, Hosting, ModelId};
use sift_plan::order::{InHand, Waits, next_call};
use sift_plan::planner::{Happening, strained};
use sift_proto::agent::AgentTold;
use sift_proto::calls::{CallHead, CallWork, ModelCall};
use sift_proto::worker::WorkerOrder;

use crate::asks::rebacklog;
use crate::calls::{HeldAt, InHandCall, PicturesAhead, pictures_ahead};
use crate::hands::Hand;
use crate::known::{WorkerKey, takes_turns};
use crate::machine::{AgentEffect, Machine, Stands, WorkerSeat};

struct ReadyModel {
    worker: WorkerKey,
    model: ModelId,
    turns: bool,
    each: f64,
    waits: bool,
    intake: ModelIntake,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ModelIntake {
    Open,
    Draining,
}

fn is_free(machine: &Machine, device: DeviceId, worker: WorkerKey) -> bool {
    worker.device == device && !machine.hands.stands_aside(worker)
}

fn ready(machine: &Machine, device: DeviceId) -> Vec<ReadyModel> {
    let draining = machine.planner.draining();
    let mut found = Vec::new();
    for (worker, seat) in machine.workers.iter().filter(|(key, _)| is_free(machine, device, **key)) {
        for (model, hosted) in seat.hosted.iter().filter(|(_, hosted)| hosted.stands == Stands::In) {
            let turns = machine.registry.model(*model).is_some_and(|known| takes_turns(known.package.kind));
            found.push(ReadyModel {
                worker: *worker,
                model: *model,
                turns,
                each: hosted.each,
                waits: hosted.waits,
                intake: if draining.contains(&Hosting { model: *model, device }) {
                    ModelIntake::Draining
                } else {
                    ModelIntake::Open
                },
            });
        }
    }
    found
}

fn soonest(machine: &Machine, model: ModelId) -> Option<CallSending> {
    let call = machine.calls.waiting(model).next()?;
    let draining = machine.planner.draining();
    let offer = |(worker, seat): (&WorkerKey, &WorkerSeat)| {
        let at = Hosting { model, device: worker.device };
        let hosted = seat.hosted.get(&model).filter(|hosted| hosted.stands == Stands::In)?;
        let ahead = pictures_ahead(&machine.calls, at);
        let takes = !draining.contains(&at) && ahead.admits(call, hosted.window());
        let ends = f64::from(ahead.calls.saturating_add(1)) * hosted.each;
        takes.then_some(PlaceOffered { sending: CallSending { worker: *worker, at, place: HeldAt::Pool }, ends, ahead })
    };
    let sooner = |one: &PlaceOffered, other: &PlaceOffered| {
        one.ends.total_cmp(&other.ends).then(one.ahead.calls.cmp(&other.ahead.calls))
    };
    machine.workers.iter().filter_map(offer).min_by(sooner).map(|offered| offered.sending)
}

fn hand_ahead(machine: &mut Machine, now: Moment, out: &mut Vec<AgentEffect>) {
    let turns = |model: &ModelId| machine.registry.model(*model).is_some_and(|known| takes_turns(known.package.kind));
    let models: Vec<ModelId> = machine.registry.models().filter(turns).collect();
    for model in models {
        while let Some(sending) = soonest(machine, model) {
            let Some(call) = machine.calls.pop(model) else { break };
            if !send(machine, now, &sending, call, out) {
                break;
            }
        }
    }
}

struct PlaceOffered {
    sending: CallSending,
    ends: f64,
    ahead: PicturesAhead,
}

struct CallSending {
    worker: WorkerKey,
    at: Hosting,
    place: HeldAt,
}

struct CallHanded {
    agent: u64,
    search: bool,
}

fn begin(machine: &mut Machine, now: Moment, sending: &CallSending, handed: &CallHanded) {
    let CallSending { worker, at, place } = *sending;
    let CallHanded { agent, search } = *handed;
    machine.planner.hear(now, Happening::Began { hosting: at });
    if place == HeldAt::Pool {
        return;
    }
    machine.hands.take(at.device, Hand::Call { agent, model: at.model, search, since: now });
    machine.workers.entry(worker).and_modify(|seat| seat.heard = now);
}

fn send(
    machine: &mut Machine,
    now: Moment,
    sending: &CallSending,
    call: crate::calls::QueuedCall,
    out: &mut Vec<AgentEffect>,
) -> bool {
    let CallSending { worker, at, place } = *sending;
    let rowed = matches!(call.work, CallWork::Encode { .. } | CallWork::Rank { .. });
    let most = machine.hosted(at).and_then(|hosted| hosted.facts.as_ref()).map_or(u32::MAX, |facts| facts.most_rows);
    if rowed && call.work.pieces() > most {
        out.push(AgentEffect::Tell { engine: call.engine, told: AgentTold::Crowded { call: call.id } });
        rebacklog(machine, now, at.model);
        return true;
    }
    let (search, mut work) = (call.search, call.work.clone());
    if let CallWork::Outline { lines, .. } = &mut work {
        *lines = machine.registry.model(at.model).and_then(|known| known.beside).map(|beside| beside.0);
    }
    let sound = !strained(&machine.planner, at.device);
    let handed = InHandCall { call, hosting: at, place, sound, withdrawn: false };
    let agent = match machine.calls.hand(handed) {
        Ok(agent) => agent,
        Err(unhanded) => {
            machine.calls.requeue(at.model, unhanded.call);
            return false;
        }
    };
    begin(machine, now, sending, &CallHanded { agent, search });
    let head = CallHead { id: agent, model: at.model.0, search };
    out.push(AgentEffect::Order { worker, order: WorkerOrder::Call(ModelCall { head, work }) });
    rebacklog(machine, now, at.model);
    true
}

fn sought(machine: &Machine, device: DeviceId) -> bool {
    let free = machine.workers.iter().filter(|(key, _)| is_free(machine, device, **key));
    let there = free.flat_map(|(_, seat)| &seat.hosted);
    let staying = there.filter(|(_, hosted)| hosted.stands != Stands::Leaving);
    staying.map(|(model, _)| model).any(|model| machine.calls.waiting(*model).any(|call| call.search))
}

fn waits(machine: &Machine, ready: &[ReadyModel], now: Moment) -> Vec<Waits> {
    let none = Backlog { units: 0, searches: 0, worth: 0.0, head: 0.0, since: now };
    let waiting = |one: &ReadyModel| {
        let first = machine.calls.waiting(one.model).next();
        let due = if one.turns { one.waits } else { first.is_some() && one.intake == ModelIntake::Open };
        let backlog = machine.planner.situation(now).backlogs.get(&one.model).copied().unwrap_or(none);
        due.then(|| Waits { model: one.model, search: first.is_some_and(|call| call.search), each: one.each, backlog })
    };
    ready.iter().filter_map(waiting).collect()
}

fn run(machine: &mut Machine, now: Moment, device: DeviceId, out: &mut Vec<AgentEffect>) {
    if machine.hands.full(device) {
        return;
    }
    let ready = ready(machine, device);
    let mut waiting = waits(machine, &ready, now);
    if sought(machine, device) {
        waiting.retain(|call| call.search);
    }
    let Some(next) = next_call(&waiting, InHand { searches: 0, bulk: 0 }, now).and_then(|at| waiting.get(at)) else {
        return;
    };
    let Some(one) = ready.iter().find(|one| one.model == next.model) else { return };
    let at = Hosting { model: one.model, device };
    if one.turns {
        machine.hosted(at).into_iter().for_each(|hosted| hosted.waits = false);
        machine.hands.take(device, Hand::Turn { model: one.model, since: now });
        machine.planner.hear(now, Happening::Began { hosting: at });
        machine.workers.entry(one.worker).and_modify(|seat| seat.heard = now);
        let order = WorkerOrder::Turn { model: one.model.0 };
        return out.push(AgentEffect::Order { worker: one.worker, order });
    }
    let Some(call) = machine.calls.pop(one.model) else { return };
    send(machine, now, &CallSending { worker: one.worker, at, place: HeldAt::Device }, call, out);
}

pub(crate) fn dispatch(machine: &mut Machine, now: Moment, out: &mut Vec<AgentEffect>) {
    let devices: Vec<DeviceId> = machine.devices.keys().copied().collect();
    hand_ahead(machine, now, out);
    for device in devices {
        run(machine, now, device, out);
    }
}
