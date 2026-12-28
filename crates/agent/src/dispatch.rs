use std::time::Duration;

use sift_core::num::real;
use sift_core::time::Moment;
use sift_plan::backlog::Backlog;
use sift_plan::hosting::{DeviceId, Hosting, ModelId};
use sift_plan::order::{InHand, Waits, next_call};
use sift_plan::planner::{Happening, strained};
use sift_proto::agent::AgentTold;
use sift_proto::calls::{CallHead, CallWork, ModelCall};
use sift_proto::worker::WorkerOrder;

use crate::asks::rebacklog;
use crate::calls::{HeldAt, InHandCall};
use crate::known::{SEATS_AHEAD, WorkerKey, decodes};
use crate::machine::{AgentEffect, Hand, Machine, Stands};

struct ReadyModel {
    worker: WorkerKey,
    model: ModelId,
    decoder: bool,
    each: f64,
    waits: bool,
    intake: ModelIntake,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ModelIntake {
    Open,
    Draining,
}

fn ready(machine: &Machine, device: DeviceId) -> Vec<ReadyModel> {
    let draining = machine.planner.draining();
    let mut found = Vec::new();
    for (worker, seat) in machine.workers.iter().filter(|(key, _)| key.device == device) {
        for (model, hosted) in seat.hosted.iter().filter(|(_, hosted)| hosted.stands == Stands::In) {
            let decoder = machine.registry.model(*model).is_some_and(|known| decodes(known.package.kind));
            found.push(ReadyModel {
                worker: *worker,
                model: *model,
                decoder,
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

fn pool(machine: &mut Machine, now: Moment, device: DeviceId, out: &mut Vec<AgentEffect>) {
    for one in ready(machine, device).into_iter().filter(|one| one.decoder && one.intake == ModelIntake::Open) {
        let at = Hosting { model: one.model, device };
        while machine.hosted(at).is_some_and(|hosted| hosted.pooled < hosted.size.saturating_mul(SEATS_AHEAD)) {
            let Some(call) = machine.calls.pop(one.model) else { break };
            if !send(machine, now, &CallSending { worker: one.worker, at, place: HeldAt::Pool }, call, out) {
                break;
            }
        }
    }
}

fn forecast(each: f64, units: u64) -> Duration {
    Duration::try_from_secs_f64(each * real(units)).unwrap_or(Duration::ZERO)
}

struct CallSending {
    worker: WorkerKey,
    at: Hosting,
    place: HeldAt,
}

struct CallHanded {
    agent: u64,
    search: bool,
    units: u64,
}

fn begin(machine: &mut Machine, now: Moment, sending: &CallSending, handed: &CallHanded) {
    let CallSending { worker, at, place } = *sending;
    let CallHanded { agent, search, units } = *handed;
    machine.planner.hear(now, Happening::Began { hosting: at });
    if let Some(hosted) = machine.hosted(at).filter(|_| place == HeldAt::Pool) {
        hosted.pooled = hosted.pooled.saturating_add(1);
        return;
    }
    let late = machine.hosted(at).map_or(now, |hosted| hosted.late(now, forecast(hosted.slowest, units)));
    machine.hands.insert(at.device, Hand::Call { agent, model: at.model, search, late });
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
    let (search, units, mut work) = (call.search, call.units, call.work.clone());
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
    begin(machine, now, sending, &CallHanded { agent, search, units });
    let head = CallHead { id: agent, model: at.model.0, search };
    out.push(AgentEffect::Order { worker, order: WorkerOrder::Call(ModelCall { head, work }) });
    rebacklog(machine, now, at.model);
    true
}

fn sought(machine: &Machine, device: DeviceId) -> bool {
    let there = machine.workers.iter().filter(|(key, _)| key.device == device).flat_map(|(_, seat)| &seat.hosted);
    let staying = there.filter(|(_, hosted)| hosted.stands != Stands::Leaving);
    staying.map(|(model, _)| model).any(|model| machine.calls.waiting(*model).any(|call| call.search))
}

fn waits(machine: &Machine, ready: &[ReadyModel], now: Moment) -> Vec<Waits> {
    let none = Backlog { units: 0, searches: 0, worth: 0.0, head: 0.0, since: now };
    let waiting = |one: &ReadyModel| {
        let first = machine.calls.waiting(one.model).next();
        let due = if one.decoder { one.waits } else { first.is_some() && one.intake == ModelIntake::Open };
        let backlog = machine.planner.situation(now).backlogs.get(&one.model).copied().unwrap_or(none);
        due.then(|| Waits { model: one.model, search: first.is_some_and(|call| call.search), each: one.each, backlog })
    };
    ready.iter().filter_map(waiting).collect()
}

fn run(machine: &mut Machine, now: Moment, device: DeviceId, out: &mut Vec<AgentEffect>) {
    if machine.hands.contains_key(&device) {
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
    if one.decoder {
        let late = machine.hosted(at).map_or(now, |hosted| {
            hosted.waits = false;
            hosted.late(now, hosted.longest_turn)
        });
        machine.hands.insert(device, Hand::Turn { model: one.model, late });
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
    for device in devices {
        pool(machine, now, device, out);
        run(machine, now, device, out);
    }
}
