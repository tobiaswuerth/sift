use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::hosting::{DeviceId, Hosting};
use sift_plan::planner::{Happening, Reasoned};
use sift_plan::reckoning::Directive;
use sift_proto::worker::WorkerOrder;

use crate::asks::supply;
use crate::known::{LoadTried, folders_of};
use crate::machine::{AgentEffect, HostedAt, LoadCompany, MOST_WORKERS, Machine, Stands, WorkerSeat};

const LOAD_UNORDERED: &str = "the agent knows no form of it for that device, or runs as many workers as it can";

fn accompany(machine: &mut Machine, device: DeviceId) -> LoadCompany {
    let mut company = LoadCompany::Alone;
    let there = machine.workers.iter_mut().filter(|(key, _)| key.device == device);
    for hosted in there.flat_map(|(_, seat)| seat.hosted.values_mut()) {
        hosted.company = LoadCompany::Beside;
        company = LoadCompany::Beside;
    }
    company
}

fn load(machine: &mut Machine, now: Moment, at: Hosting, size: u32, out: &mut Vec<AgentEffect>) -> bool {
    let Some(worker) = machine.key(at) else { return false };
    let known = machine.workers.contains_key(&worker);
    let room = known || machine.workers.len() < MOST_WORKERS;
    let Some(order) = machine.registry.load(at, size).filter(|_| room) else { return false };
    if !known {
        out.push(AgentEffect::Start { worker });
    }
    let shared = machine.sharing(worker, at.model);
    let beside = machine.registry.beside(at).filter(|_| shared.is_none());
    let each =
        machine.registry.model(at.model).and_then(|model| model.form(at.device, size)).map_or(0.0, |form| form.each);
    let company = accompany(machine, at.device);
    let folders = folders_of(&machine.registry, at.model);
    let seat = machine.workers.entry(worker).or_insert_with(|| WorkerSeat {
        heard: now,
        hosted: BTreeMap::new(),
        steps: BTreeMap::new(),
    });
    seat.heard = now;
    seat.hosted.insert(
        at.model,
        HostedAt {
            size,
            stands: Stands::Loading { since: now },
            beside: shared.unwrap_or_else(|| beside.is_none()),
            company,
            folders,
            facts: None,
            sizes: None,
            each,
            slowest: each,
            pooled: 0,
            waits: false,
            turned: 0,
            spent: 0,
            loaded_in: Duration::ZERO,
            longest_turn: Duration::ZERO,
            served: BTreeSet::new(),
        },
    );
    if let Some(companion) = beside {
        out.push(AgentEffect::Order { worker, order: WorkerOrder::Load(companion) });
    }
    out.push(AgentEffect::Order { worker, order: WorkerOrder::Load(order) });
    true
}

pub(crate) fn direct(machine: &mut Machine, now: Moment, out: &mut Vec<AgentEffect>) {
    for Reasoned { directive, reason } in machine.planner.direct(now) {
        match directive {
            Directive::Load { hosting, size } => {
                machine.reasons.insert(hosting, reason);
                if !load(machine, now, hosting, size, out) {
                    machine.planner.hear(now, Happening::Unloaded { hosting });
                    machine.registry.record(hosting, LoadTried::Refused { size, reason: LOAD_UNORDERED });
                    supply(machine, now, hosting);
                }
            }
            Directive::Unload { hosting } => {
                machine.reasons.insert(hosting, reason);
                machine.unload(hosting, out);
            }
        }
    }
}
