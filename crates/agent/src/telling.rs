use std::collections::BTreeSet;

use sift_core::num::wide;
use sift_core::time::{Moment, millis};
use sift_plan::hosting::{DeviceId, DevicePlace, Hosting, ModelId};
use sift_plan::ledger::KEPT_FREE;
use sift_plan::planner::Reason;
use sift_plan::situation::Situation;
use sift_proto::agent::{
    AgentHeld, AgentSign, AgentTold, DeviceFacts, HostingStands, HostingTold, MOST_HOSTINGS_TOLD, MachineState,
    ModelLoading,
};
use sift_proto::worker::{CallAt, LoadAt, MOST_SIGNED};

use crate::calls::unanswered;
use crate::known::{ModelKnown, SEATS_AHEAD, decodes};
use crate::machine::{AgentEffect, HostedAt, Machine, Stands};

const FILES_COMING: &str = "its files are being fetched to the agent's machine";
const NO_MEMORY_ELSEWHERE: &str =
    "where it may still load, it needs more memory than is free beyond the tenth kept free";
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

fn loading(machine: &Machine, now: Moment, engine: u32) -> Vec<ModelLoading> {
    let Some(seat) = machine.engines.get(&engine) else { return Vec::new() };
    let mut told = Vec::new();
    for (key, worker) in &machine.workers {
        for (model, hosted) in &worker.hosted {
            let (Stands::Loading { since }, Some(number)) = (hosted.stands, seat.number(*model)) else { continue };
            let LoadAt { step, steps, .. } =
                worker.steps.get(&model.0).copied().unwrap_or(LoadAt { model: model.0, step: 0, steps: 0 });
            let list = machine.registry.model(*model).and_then(|known| known.lists.get(&key.device));
            let left = list.map_or_default(|list| list.load.saturating_sub(now.since(since)));
            told.push(ModelLoading { model: number, step, steps, left_ms: millis(left) });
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

fn failure(machine: &Machine, device: DeviceId, reason: &str) -> Option<String> {
    Some(format!("{} could not load it: {reason}", machine.devices.get(&device)?.name))
}

fn crowding(machine: &Machine, known: &ModelKnown) -> Option<String> {
    known.crowded.iter().find_map(|(device, reason)| failure(machine, *device, reason))
}

fn refusal(machine: &Machine, known: &ModelKnown) -> Option<String> {
    let struck = known.refused.as_ref().and_then(|refused| failure(machine, refused.device, &refused.reason));
    struck.or_else(|| crowding(machine, known))
}

fn lacks_memory(machine: &Machine, situation: &Situation, model: ModelId) -> bool {
    let free = |at: &Hosting| {
        machine.devices.get(&at.device).map_or(0, |device| device.free.saturating_sub(device.total / KEPT_FREE))
    };
    let own = situation.footings.iter().filter(|(at, _)| at.model == model);
    own.flat_map(|(at, forms)| forms.iter().map(|form| form.bytes <= free(at))).max() == Some(false)
}

fn awaiting(machine: &Machine, situation: &Situation, model: ModelId) -> Option<String> {
    let known = machine.registry.model(model)?;
    crowding(machine, known).or_else(|| {
        let struck = refusal(machine, known)?;
        let short = lacks_memory(machine, situation, model);
        Some(if short { format!("{struck}; {NO_MEMORY_ELSEWHERE}") } else { struck })
    })
}

fn demanded(situation: &Situation) -> BTreeSet<ModelId> {
    let owed = situation.backlogs.iter().filter(|(_, backlog)| backlog.units > 0).map(|(model, _)| *model);
    situation.wanted.iter().copied().chain(owed).collect()
}

pub(crate) fn awaits_room(machine: &Machine, now: Moment) -> bool {
    let failed = |known: &ModelKnown| known.refused.is_some() || !known.crowded.is_empty();
    let held = |model: &ModelId| machine.registry.model(*model).is_some_and(failed);
    let waiting: Vec<ModelId> = machine.registry.models().filter(held).collect();
    !waiting.is_empty() && demanded(&machine.planner.situation(now)).iter().any(|model| waiting.contains(model))
}

pub(crate) fn hindrance(machine: &Machine, known: &ModelKnown) -> Option<String> {
    let unpriced = known.unpriced.as_ref().map(ToString::to_string);
    match (refusal(machine, known), unpriced) {
        (Some(refused), Some(unpriced)) => Some(format!("{refused}; {unpriced}")),
        (refused, unpriced) => refused.or(unpriced),
    }
}

fn why(reason: &Reason) -> String {
    match reason {
        Reason::Search => "a search asks for it".to_owned(),
        Reason::Work => "work waits for it".to_owned(),
        Reason::Room => "another model's work is worth more of the memory".to_owned(),
        Reason::Short { bytes } => {
            format!("another program took memory: {bytes} bytes are missing of the tenth kept free")
        }
        Reason::Rest => "nothing waits for it".to_owned(),
        Reason::Spare => "a card serves it".to_owned(),
        Reason::Unsound => "an engine found its answers unsound, so it is loaded anew".to_owned(),
    }
}

fn lodged(machine: &Machine, situation: &Situation) -> Vec<HostingTold> {
    let mut told = Vec::new();
    for (key, worker) in &machine.workers {
        for (model, hosted) in &worker.hosted {
            let Some(known) = machine.registry.model(*model) else { continue };
            let at = Hosting { model: *model, device: key.device };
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
                bytes: situation.footing(at, hosted.size).map_or(0, |footing| footing.bytes),
                why: refusal(machine, known).unwrap_or_else(|| machine.reasons.get(&at).map_or_default(why)),
            });
        }
    }
    told
}

fn unlodged(machine: &Machine, situation: &Situation, model: ModelId) -> Option<HostingTold> {
    let known = machine.registry.model(model)?;
    let package = known.package.hash;
    let told = |stands: HostingStands, why: String| HostingTold { package, card: None, stands, size: 0, bytes: 0, why };
    if machine.coming.awaited(&known.package) {
        return Some(told(HostingStands::Fetching, FILES_COMING.to_owned()));
    }
    if known.listed() {
        let waits = demanded(situation).contains(&model).then(|| awaiting(machine, situation, model)).flatten();
        return waits.map(|why| told(HostingStands::Awaited, why));
    }
    hindrance(machine, known).map(|why| told(HostingStands::Out, why))
}

pub(crate) fn state(machine: &Machine, now: Moment) -> MachineState {
    let situation = machine.planner.situation(now);
    let mut hostings = lodged(machine, &situation);
    for told in machine.registry.models().filter_map(|model| unlodged(machine, &situation, model)) {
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
