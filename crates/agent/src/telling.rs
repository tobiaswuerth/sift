use std::collections::BTreeSet;

use sift_core::num::wide;
use sift_core::time::{Moment, millis};
use sift_model::gpu::gigabytes;
use sift_plan::hosting::{DevicePlace, Hosting, ModelId};
use sift_plan::planner::{Reason, held_at, load_began, load_turn, load_usual};
use sift_plan::situation::Situation;
use sift_proto::agent::{
    AgentHeld, AgentSign, AgentTold, DeviceFacts, HostingStands, HostingTold, MOST_HOSTINGS_TOLD, MachineState,
    ModelLoading,
};
use sift_proto::worker::{CallAt, LoadAt, MOST_SIGNED};

use crate::able::{AND, Verdict, coming, driver_told, judge, processor_told, remarks, why};
use crate::calls::{asked_for, unanswered};
use crate::known::{SEATS_AHEAD, WorkerKey, decodes};
use crate::machine::{AgentEffect, HostedAt, Machine, Stands, first_in_turn};

const QUEUED: &str = "it waits in the model worker until the load of another model there has ended";
const FILES_COMING: &str = "its files are being fetched to the agent's machine";
const CALLS_AHEAD: u32 = 2;

const fn card(place: DevicePlace) -> Option<u32> {
    match place {
        DevicePlace::Card(number) => Some(number),
        DevicePlace::Processor => None,
    }
}

pub(crate) fn devices_told(machine: &Machine) -> Vec<DeviceFacts> {
    let told = |device: &crate::known::DeviceRead| DeviceFacts {
        card: card(device.place),
        name: device.name.clone(),
        total: device.total,
        free: device.free,
    };
    machine.devices.values().map(told).collect()
}

fn standing(machine: &Machine, model: ModelId) -> Option<&HostedAt> {
    let hosted = machine.workers.values().filter_map(|seat| seat.hosted.get(&model));
    hosted
        .filter(|hosted| hosted.stands == Stands::In)
        .min_by_key(|hosted| hosted.sizes.as_ref().map_or(1, sift_plan::sizes::CallSizes::asked))
}

pub(crate) fn facts_told(machine: &Machine, model: ModelId) -> Vec<AgentEffect> {
    let Some(hosted) = standing(machine, model) else { return Vec::new() };
    let Some(mut facts) = hosted.facts.clone() else { return Vec::new() };
    let lodged = || {
        let held = machine.workers.values().filter_map(|seat| seat.hosted.get(&model));
        held.filter(|one| one.stands == Stands::In)
    };
    let rows = lodged().filter_map(|one| Some(one.facts.as_ref()?.most_rows));
    facts.most_rows = rows.min().unwrap_or(facts.most_rows);
    let decoder = machine.registry.model(model).is_some_and(|known| decodes(known.package.kind));
    let on_one = |one: &HostedAt| if decoder { one.size.saturating_mul(SEATS_AHEAD) } else { CALLS_AHEAD };
    let ahead = lodged().map(on_one).fold(0, u32::saturating_add);
    let size = hosted.sizes.as_ref().map_or(1, sift_plan::sizes::CallSizes::asked);
    let tell = |user: crate::machine::UserOf| AgentEffect::Tell {
        engine: user.engine,
        told: AgentTold::Facts { model: user.number, facts: facts.clone(), size, ahead },
    };
    machine.users(model).into_iter().map(tell).collect()
}

fn queued(machine: &Machine, worker: WorkerKey, model: ModelId) -> bool {
    let at = Hosting { model, device: worker.device };
    load_turn(&machine.planner, at).is_some() && first_in_turn(machine, worker) != Some(model)
}

fn begun(machine: &Machine, at: Hosting) -> Option<Moment> {
    load_turn(&machine.planner, at).filter(|turn| turn.place > 0).and_then(|_| load_began(&machine.planner, at))
}

fn loading(machine: &Machine, now: Moment, engine: u32) -> Vec<ModelLoading> {
    let Some(seat) = machine.engines.get(&engine) else { return Vec::new() };
    let mut told = Vec::new();
    for (key, worker) in &machine.workers {
        for (model, hosted) in &worker.hosted {
            let (Stands::Loading { since }, Some(number)) = (hosted.stands, seat.number(*model)) else { continue };
            if standing(machine, *model).is_some() {
                continue;
            }
            let LoadAt { step, steps, .. } =
                worker.steps.get(&model.0).copied().unwrap_or(LoadAt { model: model.0, step: 0, steps: 0 });
            let at = Hosting { model: *model, device: key.device };
            let since = if queued(machine, *key, *model) { now } else { begun(machine, at).unwrap_or(since) };
            let usual = load_usual(&machine.planner, at).unwrap_or_default();
            let (spent_ms, usual_ms) = (millis(now.since(since)), millis(usual));
            told.push(ModelLoading { model: number, step, steps, spent_ms, usual_ms });
        }
    }
    told
}

pub(crate) fn sign(machine: &mut Machine, now: Moment, out: &mut Vec<AgentEffect>) {
    let engines: Vec<u32> = machine.engines.keys().copied().collect();
    let most = usize::try_from(MOST_SIGNED).unwrap_or(usize::MAX);
    for engine in engines {
        let calls: Vec<CallAt> = machine
            .calls
            .held()
            .filter(|held| held.call.engine == engine)
            .map(|held| CallAt { id: held.call.id, done: 0 })
            .take(most)
            .collect();
        let mut loading = loading(machine, now, engine);
        loading.truncate(most);
        out.push(AgentEffect::Tell { engine, told: AgentTold::Sign(AgentSign { calls, loading }) });
    }
}

fn demanded(situation: &Situation) -> BTreeSet<ModelId> {
    let owed = situation.backlogs.iter().filter(|(_, backlog)| backlog.units > 0).map(|(model, _)| *model);
    situation.wanted.iter().copied().chain(owed).collect()
}

pub(crate) fn awaits_place(machine: &Machine, now: Moment) -> bool {
    demanded(&machine.planner.situation(now)).iter().any(|model| standing(machine, *model).is_none())
}

fn ordered_for(reason: &Reason) -> String {
    match reason {
        Reason::Search => "a search asks for it".to_owned(),
        Reason::Work => "work waits for it".to_owned(),
        Reason::Room => "another model's work is worth more of the memory".to_owned(),
        Reason::Short { bytes } => {
            format!("the device was short of memory: {} were missing of the tenth kept free", gigabytes(*bytes))
        }
        Reason::Rest => "nothing waits for it".to_owned(),
        Reason::Spare => "a card serves it".to_owned(),
        Reason::Unsound => "an engine found its answers unsound, so it is loaded anew".to_owned(),
    }
}

fn lies_for(machine: &Machine, at: Hosting, demanded: &BTreeSet<ModelId>) -> String {
    let Some(reason) = machine.reasons.get(&at) else { return String::new() };
    let waited_for = demanded.contains(&at.model) || asked_for(&machine.calls, at.model);
    let over = matches!(reason, Reason::Search | Reason::Work) && !waited_for;
    ordered_for(if over { &Reason::Rest } else { reason })
}

fn lodged(machine: &Machine, now: Moment) -> Vec<HostingTold> {
    let mut told = Vec::new();
    let demanded = demanded(&machine.planner.situation(now));
    for (key, worker) in &machine.workers {
        for (model, hosted) in &worker.hosted {
            let Some(known) = machine.registry.model(*model) else { continue };
            let at = Hosting { model: *model, device: key.device };
            let mut said = remarks(&judge(machine, *model, now));
            said.extend(match key.device.place {
                DevicePlace::Card(_) => driver_told(machine),
                DevicePlace::Processor => processor_told(machine),
            });
            said.extend(queued(machine, *key, *model).then(|| QUEUED.to_owned()));
            let stands = match hosted.stands {
                Stands::Loading { .. } => HostingStands::Loading,
                Stands::In => HostingStands::In,
                Stands::Leaving => HostingStands::Leaving,
            };
            told.push(HostingTold {
                package: known.package.hash,
                card: card(key.device.place),
                stands,
                size: hosted.size,
                bytes: held_at(&machine.planner, at),
                why: if said.is_empty() { lies_for(machine, at, &demanded) } else { said.join(AND) },
            });
        }
    }
    told
}

fn unlodged(machine: &Machine, now: Moment, wanted: &BTreeSet<ModelId>, model: ModelId) -> Option<HostingTold> {
    let known = machine.registry.model(model)?;
    let package = known.package.hash;
    let told = |stands: HostingStands, why: String| HostingTold { package, card: None, stands, size: 0, bytes: 0, why };
    if coming(machine, model) {
        return Some(told(HostingStands::Fetching, FILES_COMING.to_owned()));
    }
    let judged = judge(machine, model, now);
    let stands = if judged.verdict == Verdict::Unable { HostingStands::Out } else { HostingStands::Awaited };
    let said = stands == HostingStands::Out || wanted.contains(&model);
    said.then(|| told(stands, why(&judged)))
}

pub(crate) fn state(machine: &Machine, now: Moment) -> MachineState {
    let wanted = demanded(&machine.planner.situation(now));
    let mut hostings = lodged(machine, now);
    for told in machine.registry.models().filter_map(|model| unlodged(machine, now, &wanted, model)) {
        if !hostings.iter().any(|one| one.package == told.package) {
            hostings.push(told);
        }
    }
    hostings.truncate(usize::try_from(MOST_HOSTINGS_TOLD).unwrap_or(usize::MAX));
    MachineState { devices: devices_told(machine), hostings }
}

pub(crate) fn held(machine: &Machine, now: Moment) -> AgentHeld {
    let (engines, calls) = (wide(machine.engines.len()), wide(unanswered(&machine.calls)));
    AgentHeld { state: state(machine, now), engines, calls }
}
