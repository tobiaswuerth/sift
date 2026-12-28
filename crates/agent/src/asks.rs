use sift_core::hash::ContentHash;
use sift_core::time::Moment;
use sift_model::priced::ModelPriced;
use sift_plan::backlog::Backlog;
use sift_plan::hosting::{DeviceId, Hosting, ModelId};
use sift_plan::lodgings::Supply;
use sift_plan::planner::{Happening, Reason};
use sift_proto::agent::AgentTold;
use sift_proto::asks::{EngineAsk, PackageAt, WorkWaits};
use sift_proto::calls::ModelCall;
use sift_proto::worker::{ModelKind, VERSION};

use crate::calls::QueuedCall;
use crate::known::{DeviceRead, FolderTaken, ModelKnown, Unpriced, built_on, decodes};
use crate::machine::{AgentEffect, EngineSeat, MOST_ENGINES, Machine, Stale};
use crate::telling::{devices_told, facts_told, hindrance, state};

const FULL: &str = "the agent serves as many engines as it can: end one of them first";
const UNUSED: &str = "the engine did not say which package that model is: use the same sift on both ends";
const TOO_MANY_MODELS: &str = "the agent knows as many models as it can hold: end it on its machine with `sift agent --end`; sift's own \
     agent is started anew by the next call, one that listens is started there by hand";
const UNPRICED: &str = "the model cannot be loaded on any device of this agent";
const FETCHING: &str =
    "the model's files are being fetched to the agent's machine: its meaning joins the search once they are there";
const FIRST_WORTH: f64 = 1.0;

pub(crate) fn join(machine: &mut Machine, engine: u32, out: &mut Vec<AgentEffect>) {
    if machine.engines.len() >= MOST_ENGINES {
        out.push(AgentEffect::Tell { engine, told: AgentTold::Refused { call: 0, reason: FULL.to_owned() } });
        out.push(AgentEffect::Part { engine });
        return;
    }
    machine.engines.insert(engine, EngineSeat::default());
    let told = AgentTold::Joined { version: VERSION, devices: devices_told(machine) };
    out.push(AgentEffect::Tell { engine, told });
}

fn priced(machine: &Machine, package: &PackageAt, device: &DeviceRead) -> Result<ModelPriced, Unpriced> {
    if package.folder.is_empty() {
        return Err(Unpriced::NoPackage);
    }
    let unfetched = || machine.coming.failure(package).map(|reason| Unpriced::Unfetched(reason.to_owned()));
    match machine.pricer.priced(package, device) {
        Ok(list) if list.forms.is_empty() => unfetched().map_or(Ok(list), Err),
        Ok(list) => Ok(list),
        Err(unfit) => Err(unfetched().unwrap_or(Unpriced::Unfit(unfit))),
    }
}

pub(crate) fn price(machine: &mut Machine, now: Moment, hosting: Hosting) {
    let listed = machine.registry.model(hosting.model).zip(machine.devices.get(&hosting.device));
    let due = listed.filter(|(known, _)| !machine.coming.awaited(&known.package));
    let Some((known, device)) = due else { return };
    let list = priced(machine, &known.package, device);
    machine.registry.list(hosting, list);
    supply(machine, now, hosting);
}

pub(crate) fn supply(machine: &mut Machine, now: Moment, hosting: Hosting) {
    let alone = machine.registry.model(hosting.model).is_some_and(|known| known.package.kind != ModelKind::Lines);
    if !alone {
        return;
    }
    let priced = machine.registry.prices(hosting);
    let supplied = priced.map_or(Supply::Unpriced { hosting }, |prices| Supply::Priced { hosting, prices });
    machine.planner.supply(now, supplied);
}

pub(crate) fn rebacklog(machine: &mut Machine, now: Moment, model: ModelId) {
    if machine.registry.model(model).is_none() {
        return;
    }
    let told: Vec<Backlog> = machine.engines.values().filter_map(|seat| seat.owed.get(&model).copied()).collect();
    let head = told
        .iter()
        .map(|owed| owed.head)
        .fold(None, |best: Option<f64>, head| Some(best.map_or(head, |held| held.max(head))));
    let head = head.filter(|head| *head > 0.0).unwrap_or(FIRST_WORTH);
    let queued = machine.calls.waiting(model).map(|call| call.units).fold(0, u64::saturating_add);
    let sought = machine.calls.waiting(model).filter(|call| call.search);
    let searches = sought.map(|call| call.units).fold(0, u64::saturating_add);
    let waiting = machine.calls.waiting(model).map(|call| call.since).min();
    let since = told.iter().map(|owed| owed.since).chain(waiting).min().unwrap_or(now);
    let units = told.iter().map(|owed| owed.units).fold(queued, u64::saturating_add);
    let worth = sift_core::num::real(queued).mul_add(head, told.iter().map(|owed| owed.worth).sum::<f64>());
    machine.planner.hear(now, Happening::Waits { model, backlog: Backlog { units, searches, worth, head, since } });
}

fn keep(machine: &mut Machine, now: Moment, model: ModelId) {
    let stay = machine.gaps.entry(model).or_default().stay();
    machine.planner.hear(now, Happening::Sought { model, stay });
    machine.mark(Stale::Now);
}

fn seek(machine: &mut Machine, now: Moment, model: ModelId) {
    if unable(machine, model).is_some() {
        return;
    }
    machine.gaps.entry(model).or_default().mark(now);
    keep(machine, now, model);
}

pub(crate) fn fail_unable(machine: &mut Machine, model: ModelId, out: &mut Vec<AgentEffect>) {
    let Some(why) = unable(machine, model) else { return };
    let reason = format!("{UNPRICED}: {why}");
    while let Some(call) = machine.calls.pop(model) {
        let number = machine.engines.get(&call.engine).and_then(|seat| seat.number(model)).unwrap_or(0);
        let told = AgentTold::Unable { call: call.id, model: number, reason: reason.clone() };
        out.push(AgentEffect::Tell { engine: call.engine, told });
    }
    for user in machine.users(model) {
        let told = AgentTold::Unable { call: 0, model: user.number, reason: reason.clone() };
        out.push(AgentEffect::Tell { engine: user.engine, told });
    }
}

pub(crate) fn settle_unable(machine: &mut Machine, now: Moment, model: ModelId, out: &mut Vec<AgentEffect>) {
    fail_unable(machine, model, out);
    rebacklog(machine, now, model);
}

struct FolderPriced {
    hosting: Hosting,
    list: Result<ModelPriced, Unpriced>,
}

fn folder_priced(machine: &Machine, model: ModelId, package: &PackageAt) -> Vec<FolderPriced> {
    if machine.coming.awaited(package) {
        return Vec::new();
    }
    let on = |(id, device): (&DeviceId, &DeviceRead)| FolderPriced {
        hosting: Hosting { model, device: *id },
        list: priced(machine, package, device),
    };
    machine.devices.iter().map(on).collect()
}

fn stands_elsewhere(machine: &Machine, model: ModelId, package: &PackageAt) -> bool {
    machine.registry.model(model).is_some_and(|known| {
        known.package.folder != package.folder && (known.listed() || machine.coming.awaited(&known.package))
    })
}

fn serves_as_much(machine: &Machine, model: ModelId, lists: &[FolderPriced]) -> bool {
    let fits = |one: &FolderPriced| one.list.as_ref().is_ok_and(|list| !list.forms.is_empty());
    let served = |device| machine.registry.model(model).is_some_and(|known| known.serves(device));
    lists.iter().any(fits) && lists.iter().all(|one| fits(one) || !served(one.hosting.device))
}

fn forget_tries(machine: &mut Machine, now: Moment, model: ModelId) {
    let devices: Vec<DeviceId> = machine.devices.keys().copied().collect();
    for tried in built_on(&machine.registry, model) {
        for hosting in devices.iter().map(|device| Hosting { model: tried, device: *device }) {
            machine.planner.supply(now, Supply::Unpriced { hosting });
            supply(machine, now, hosting);
        }
    }
}

fn place(machine: &mut Machine, now: Moment, model: ModelId, package: &PackageAt) {
    let guarded = stands_elsewhere(machine, model, package);
    let lists = if guarded { folder_priced(machine, model, package) } else { Vec::new() };
    let loads = serves_as_much(machine, model, &lists);
    if (loads || !guarded) && machine.registry.place(model, package) == FolderTaken::Anew {
        forget_tries(machine, now, model);
    }
    if loads {
        for FolderPriced { hosting, list } in lists {
            machine.registry.list(hosting, list);
            supply(machine, now, hosting);
        }
        return;
    }
    let devices: Vec<_> = machine.devices.keys().copied().collect();
    for device in devices {
        price(machine, now, Hosting { model, device });
    }
}

struct ModelUsing<'a> {
    engine: u32,
    number: u32,
    package: &'a PackageAt,
    beside: Option<&'a PackageAt>,
}

fn register(machine: &mut Machine, now: Moment, using: &ModelUsing<'_>, out: &mut Vec<AgentEffect>) {
    let ModelUsing { engine, number, package, beside } = *using;
    let taken = machine.engines.get(&engine).is_some_and(|seat| seat.takes(number));
    let Some(model) = taken.then(|| machine.registry.know(package, beside)).flatten() else {
        out.push(AgentEffect::Tell {
            engine,
            told: AgentTold::Refused { call: 0, reason: TOO_MANY_MODELS.to_owned() },
        });
        return;
    };
    let companion = machine.registry.model(model).and_then(|known| known.beside);
    if let Some((lines, at)) = companion.zip(beside) {
        place(machine, now, lines, at);
    }
    place(machine, now, model, package);
    let before = machine.engines.get_mut(&engine).and_then(|seat| {
        let before = seat.uses.insert(number, model).filter(|before| *before != model)?;
        seat.number(before).is_none().then(|| seat.owed.remove(&before)).map(|_| before)
    });
    if let Some(before) = before {
        rebacklog(machine, now, before);
    }
    settle_unable(machine, now, model, out);
    out.extend(
        facts_told(machine, model)
            .into_iter()
            .filter(|told| matches!(told, AgentEffect::Tell { engine: to, .. } if *to == engine)),
    );
    machine.mark(Stale::Now);
}

fn owes(machine: &mut Machine, now: Moment, engine: u32, waits: &WorkWaits) {
    let Some(seat) = machine.engines.get_mut(&engine) else { return };
    let Some(model) = seat.uses.get(&waits.model).copied() else { return };
    let since = Moment::at(now.nanos().saturating_sub(waits.waited_ms.saturating_mul(1_000_000)));
    if waits.units == 0 {
        seat.owed.remove(&model);
    } else {
        let owed = Backlog { units: waits.units, searches: 0, worth: waits.worth, head: waits.head, since };
        seat.owed.insert(model, owed);
    }
    rebacklog(machine, now, model);
    if waits.units > 0 {
        machine.await_work(model);
    } else {
        machine.mark(Stale::Soon);
    }
}

pub(crate) struct Brought {
    pub(crate) package: ContentHash,
    pub(crate) failed: Option<String>,
}

pub(crate) fn await_files(machine: &mut Machine, package: ContentHash, folder: String) {
    machine.coming.begin(package, folder);
}

pub(crate) fn coming(machine: &Machine, model: ModelId) -> bool {
    let Some(known) = machine.registry.model(model) else { return false };
    let beside = known.beside.and_then(|beside| machine.registry.model(beside));
    [Some(known), beside].into_iter().flatten().any(|one| machine.coming.awaited(&one.package))
}

pub(crate) fn take_files(machine: &mut Machine, now: Moment, brought: Brought, out: &mut Vec<AgentEffect>) {
    let Brought { package, failed } = brought;
    let Some(folder) = machine.coming.end(&package, failed) else { return };
    let models: Vec<ModelId> = machine.registry.models().collect();
    let devices: Vec<_> = machine.devices.keys().copied().collect();
    let lies = |known: &ModelKnown| known.package.hash == package && known.package.folder == folder;
    let held = |model: &ModelId| machine.registry.model(*model).is_some_and(lies);
    let own: Vec<ModelId> = models.iter().copied().filter(held).collect();
    for hosting in own.iter().flat_map(|model| devices.iter().map(|device| Hosting { model: *model, device: *device }))
    {
        price(machine, now, hosting);
    }
    for model in models {
        for device in &devices {
            supply(machine, now, Hosting { model, device: *device });
        }
        settle_unable(machine, now, model, out);
    }
    machine.mark(Stale::Now);
}

pub(crate) fn unable(machine: &Machine, model: ModelId) -> Option<String> {
    let known = machine.registry.model(model).filter(|_| !machine.devices.is_empty())?;
    let beside = known.beside.and_then(|beside| machine.registry.model(beside));
    let lacking = [Some(known), beside].into_iter().flatten().find(|one| !one.listed())?;
    hindrance(machine, lacking)
}

fn withdraw(machine: &mut Machine, now: Moment, engine: u32, id: Option<u64>) {
    for model in machine.calls.withdraw(engine, id) {
        rebacklog(machine, now, model);
    }
    machine.mark(Stale::Soon);
}

fn call(machine: &mut Machine, now: Moment, engine: u32, call: ModelCall, out: &mut Vec<AgentEffect>) {
    let ModelCall { head, work } = call;
    let refuse = |reason: &str| AgentEffect::Tell {
        engine,
        told: AgentTold::Refused { call: head.id, reason: reason.to_owned() },
    };
    let used = machine.engines.get(&engine).and_then(|seat| seat.uses.get(&head.model)).copied();
    let Some(model) = used else { return out.push(refuse(UNUSED)) };
    let search = head.search && machine.registry.model(model).is_some_and(|known| !decodes(known.package.kind));
    let queued = QueuedCall { engine, id: head.id, search, units: work.units(), work, since: now };
    if search && coming(machine, model) {
        return out.push(refuse(FETCHING));
    }
    if let Some(why) = unable(machine, model) {
        let told = AgentTold::Unable { call: head.id, model: head.model, reason: format!("{UNPRICED}: {why}") };
        return out.push(AgentEffect::Tell { engine, told });
    }
    if machine.calls.queue(model, queued).is_err() {
        return out.push(AgentEffect::Tell { engine, told: AgentTold::Crowded { call: head.id } });
    }
    if search {
        keep(machine, now, model);
    }
    rebacklog(machine, now, model);
    machine.await_work(model);
}

fn rework(machine: &mut Machine, now: Moment) {
    let any = machine.engines.values().any(|seat| seat.busy);
    machine.planner.hear(now, Happening::Works { busy: any });
    machine.mark(Stale::Soon);
}

fn seek_all(machine: &mut Machine, now: Moment, engine: u32, numbers: &[u32]) {
    let uses = machine.engines.get(&engine).map_or_default(|seat| seat.uses.clone());
    for model in numbers.iter().filter_map(|number| uses.get(number)) {
        seek(machine, now, *model);
    }
}

fn renew(machine: &mut Machine, now: Moment, engine: u32, number: u32, out: &mut Vec<AgentEffect>) {
    let Some(model) = machine.engines.get(&engine).and_then(|seat| seat.uses.get(&number)).copied() else { return };
    let devices: Vec<_> = machine.devices.keys().copied().collect();
    for at in devices.into_iter().map(|device| Hosting { model, device }) {
        let served = machine.hosted(at).is_some_and(|hosted| hosted.served.contains(&engine));
        if served && machine.planner.release(at, now) {
            machine.reasons.insert(at, Reason::Unsound);
            machine.unload(at, out);
        }
    }
    machine.mark(Stale::Soon);
}

fn attend(machine: &mut Machine, now: Moment, engine: u32, ask: &EngineAsk, out: &mut Vec<AgentEffect>) {
    match ask {
        EngineAsk::Works { busy } => {
            machine.engines.entry(engine).and_modify(|seat| seat.busy = *busy);
            rework(machine, now);
        }
        EngineAsk::Status => out.push(AgentEffect::Tell { engine, told: AgentTold::State(state(machine, now)) }),
        EngineAsk::Bye => {
            leave(machine, now, engine);
            out.push(AgentEffect::Part { engine });
        }
        EngineAsk::End | EngineAsk::Close { .. } => out.push(AgentEffect::Close),
        EngineAsk::Join { .. }
        | EngineAsk::Uses { .. }
        | EngineAsk::Waits(_)
        | EngineAsk::Sought { .. }
        | EngineAsk::Call(_)
        | EngineAsk::Withdraw { .. }
        | EngineAsk::Renew { .. } => {}
    }
}

pub(crate) fn ask(machine: &mut Machine, now: Moment, engine: u32, ask: EngineAsk, out: &mut Vec<AgentEffect>) {
    match ask {
        EngineAsk::Uses { model, package, beside } => {
            register(
                machine,
                now,
                &ModelUsing { engine, number: model, package: &package, beside: beside.as_ref() },
                out,
            );
        }
        EngineAsk::Waits(waits) => owes(machine, now, engine, &waits),
        EngineAsk::Sought { models } => seek_all(machine, now, engine, &models),
        EngineAsk::Call(asked) => call(machine, now, engine, asked, out),
        EngineAsk::Withdraw { id } => withdraw(machine, now, engine, Some(id)),
        EngineAsk::Renew { model } => renew(machine, now, engine, model, out),
        of_the_engine @ (EngineAsk::Join { .. }
        | EngineAsk::Works { .. }
        | EngineAsk::Status
        | EngineAsk::Bye
        | EngineAsk::End
        | EngineAsk::Close { .. }) => attend(machine, now, engine, &of_the_engine, out),
    }
}

pub(crate) fn leave(machine: &mut Machine, now: Moment, engine: u32) {
    let Some(seat) = machine.engines.remove(&engine) else { return };
    withdraw(machine, now, engine, None);
    for hosted in machine.workers.values_mut().flat_map(|worker| worker.hosted.values_mut()) {
        hosted.served.remove(&engine);
    }
    for model in seat.uses.values() {
        rebacklog(machine, now, *model);
        if machine.users(*model).is_empty() {
            machine.planner.hear(now, Happening::Unsought { model: *model });
        }
    }
    rework(machine, now);
}
