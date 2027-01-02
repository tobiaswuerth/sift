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
use sift_proto::worker::{CallAt, MOST_SIGNED};

use crate::able::{
    AND, Verdict, cards_hindered, coming, driver_told, judge, judge_waiting, processor_told, remarks, why,
};
use crate::calls::{asked_for, unanswered};
use crate::known::{CardsRead, WorkerKey, takes_turns};
use crate::machine::{AgentEffect, HostedAt, Machine, Stands, WorkerSeat, first_in_turn};
use crate::preparing::preparing;

const QUEUED: &str = "it waits in the model worker until the load of another model there has ended";
const FILES_COMING: &str = "its files are being fetched to the agent's machine";
const CHECK_UNRECORDED: &str = "the check of its files could not be recorded, so each load reads them whole";
const CALLS_AHEAD: u32 = 2;

const fn card(place: DevicePlace) -> Option<u32> {
    match place {
        DevicePlace::Card(number) => Some(number),
        DevicePlace::Processor => None,
    }
}

pub(crate) fn devices_told(machine: &Machine) -> Vec<DeviceFacts> {
    let silent = matches!(machine.cards, CardsRead::Unanswered { .. });
    let told = |device: &crate::known::DeviceRead| DeviceFacts {
        card: card(device.place),
        name: device.name.clone(),
        total: device.total,
        free: (device.place == DevicePlace::Processor || !silent).then_some(device.free),
    };
    machine.devices.values().map(told).collect()
}

struct HostedCopy<'a> {
    on_card: bool,
    hosted: &'a HostedAt,
}

fn served_by<'a>(key: &WorkerKey, seat: &'a WorkerSeat, model: ModelId) -> Option<HostedCopy<'a>> {
    let hosted = seat.hosted.get(&model).filter(|hosted| hosted.stands == Stands::In)?;
    Some(HostedCopy { on_card: matches!(key.device.place, DevicePlace::Card(_)), hosted })
}

fn serving(machine: &Machine, model: ModelId) -> Vec<&HostedAt> {
    let all: Vec<HostedCopy<'_>> =
        machine.workers.iter().filter_map(|(key, seat)| served_by(key, seat, model)).collect();
    let card_serves = all.iter().any(|one| one.on_card);
    all.into_iter().filter(|one| one.on_card || !card_serves).map(|one| one.hosted).collect()
}

fn standing(machine: &Machine, model: ModelId) -> Option<&HostedAt> {
    let served = serving(machine, model).into_iter();
    served.min_by_key(|hosted| hosted.sizes.as_ref().map_or(1, sift_plan::sizes::CallSizes::asked))
}

pub(crate) fn facts_told(machine: &Machine, model: ModelId) -> Vec<AgentEffect> {
    let Some(hosted) = standing(machine, model) else { return Vec::new() };
    let Some(mut facts) = hosted.facts.clone() else { return Vec::new() };
    let lodged = || serving(machine, model).into_iter();
    let rows = lodged().filter_map(|one| Some(one.facts.as_ref()?.most_rows));
    facts.most_rows = rows.min().unwrap_or(facts.most_rows);
    let turns = machine.registry.model(model).is_some_and(|known| takes_turns(known.package.kind));
    let on_one = |one: &HostedAt| if turns { one.window().calls } else { CALLS_AHEAD };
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
            let told_step = worker.steps.get(&model.0);
            let [step, steps] = told_step.map_or([0, 0], |load| [load.step, load.steps]);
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
            let judged = judge(machine, *model, now);
            let mut said = remarks(&judged);
            said.extend(match key.device.place {
                DevicePlace::Card(_) => driver_told(machine),
                DevicePlace::Processor => processor_told(machine),
            });
            if key.device.place == DevicePlace::Processor {
                let fresh: Vec<String> =
                    cards_hindered(&judged).into_iter().filter(|one| !said.contains(one)).collect();
                said.extend(fresh);
            }
            said.extend(queued(machine, *key, *model).then(|| QUEUED.to_owned()));
            said.extend(preparing(machine, at));
            said.extend(hosted.unrecorded.as_ref().map(|reason| format!("{CHECK_UNRECORDED}: {reason}")));
            said.extend(hosted.noted.iter().cloned());
            said.extend(machine.registry.altered.why(known));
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

fn files_coming(machine: &Machine, model: ModelId) -> String {
    let known = machine.registry.model(model);
    let beside = known.and_then(|known| machine.registry.model(known.beside?));
    let arrived = known.into_iter().chain(beside).find_map(|one| machine.coming.arrived(&one.package));
    arrived.map_or_else(
        || FILES_COMING.to_owned(),
        |arrived| format!("{FILES_COMING}: {} % of {} are here", arrived.share(), gigabytes(arrived.length)),
    )
}

fn unlodged(machine: &Machine, now: Moment, situation: &Situation, model: ModelId) -> Option<HostingTold> {
    let known = machine.registry.model(model)?;
    let package = known.package.hash;
    let told = |stands: HostingStands, why: String| HostingTold { package, card: None, stands, size: 0, bytes: 0, why };
    if coming(machine, model) {
        return Some(told(HostingStands::Fetching, files_coming(machine, model)));
    }
    let (judged, altered) = (judge_waiting(machine, situation, model, now), machine.registry.altered.why(known));
    let stands = if judged.verdict == Verdict::Unable { HostingStands::Out } else { HostingStands::Awaited };
    let said = stands == HostingStands::Out || demanded(situation).contains(&model) || altered.is_some();
    let reasons = altered.into_iter().chain(Some(why(&judged)).filter(|why| !why.is_empty()));
    said.then(|| told(stands, reasons.collect::<Vec<String>>().join(AND)))
}

pub(crate) fn state(machine: &Machine, now: Moment) -> MachineState {
    let situation = machine.planner.situation(now);
    let mut hostings = lodged(machine, now);
    for told in machine.registry.models().filter_map(|model| unlodged(machine, now, &situation, model)) {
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
