use std::collections::{BTreeMap, BTreeSet};

use sift_core::time::Moment;
use sift_plan::hosting::{DeviceId, Hosting};
use sift_plan::planner::Reasoned;
use sift_plan::reckoning::Directive;
use sift_proto::worker::WorkerOrder;

use crate::known::{WorkerKey, folders_of};
use crate::machine::{AgentEffect, HostedAt, LoadCompany, MOST_WORKERS, Machine, Stands, WorkerSeat, loads};
use crate::pairing::{LoadOrdered, ordered};

fn accompany(machine: &mut Machine, device: DeviceId) -> LoadCompany {
    let mut company = LoadCompany::Alone;
    let there = machine.workers.iter_mut().filter(|(key, _)| key.device == device);
    for hosted in there.flat_map(|(_, seat)| seat.hosted.values_mut()) {
        hosted.company = LoadCompany::Beside;
        company = LoadCompany::Beside;
    }
    company
}

fn has_room(machine: &Machine, worker: WorkerKey) -> bool {
    machine.workers.contains_key(&worker) || machine.workers.len() < MOST_WORKERS
}

fn load(machine: &mut Machine, now: Moment, at: Hosting, size: u32, out: &mut Vec<AgentEffect>) {
    let ordered = ordered(&machine.registry, at, size).filter(|ordered| has_room(machine, ordered.worker));
    let Some(LoadOrdered { worker, own, beside, each }) = ordered else { return };
    if !machine.workers.contains_key(&worker) {
        out.push(AgentEffect::Start { worker });
    }
    let shared = machine.sharing(worker, at.model);
    let beside = beside.filter(|_| shared.is_none());
    let queued = machine.workers.get(&worker).is_some_and(loads);
    let company = if queued { LoadCompany::Beside } else { accompany(machine, at.device) };
    let folders = folders_of(&machine.registry, at.model);
    let seat = machine.workers.entry(worker).or_insert_with(|| WorkerSeat {
        heard: now,
        used: None,
        still: 0,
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
            waits: false,
            turned: 0,
            spent: 0,
            served: BTreeSet::new(),
            unrecorded: None,
            noted: Vec::new(),
        },
    );
    if let Some(companion) = beside {
        out.push(AgentEffect::Order { worker, order: WorkerOrder::Load(companion) });
    }
    out.push(AgentEffect::Order { worker, order: WorkerOrder::Load(own) });
}

pub(crate) fn direct(machine: &mut Machine, now: Moment, out: &mut Vec<AgentEffect>) {
    for Reasoned { directive, reason } in machine.planner.direct(now) {
        match directive {
            Directive::Load { hosting, size } => {
                machine.reasons.insert(hosting, reason);
                load(machine, now, hosting, size, out);
            }
            Directive::Unload { hosting } => {
                machine.reasons.insert(hosting, reason);
                machine.unload(hosting, out);
            }
        }
    }
}
