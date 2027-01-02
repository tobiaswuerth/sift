use sift_core::hash::ContentHash;
use sift_core::time::Moment;
use sift_model::priced::ModelPriced;
use sift_model::unfit::Unfit;
use sift_plan::hosting::{DeviceId, Hosting, ModelId};
use sift_plan::lodgings::Supply;
use sift_proto::asks::PackageAt;
use sift_proto::worker::ModelKind;

use crate::known::{DeviceRead, FolderTaken, ModelKnown, Pricer, Unpriced, built_on, known_in};
use crate::machine::{AgentEffect, Machine, Stale};
use crate::pairing::prices;

#[derive(Clone, Copy)]
struct PackageOn<'a> {
    package: &'a PackageAt,
    device: &'a DeviceRead,
}

fn priced(machine: &Machine, known: &ModelKnown, at: PackageOn<'_>) -> Result<ModelPriced, Unpriced> {
    let PackageOn { package, device } = at;
    if package.folder.is_empty() {
        return Err(Unpriced::NoPackage);
    }
    let unfetched = || machine.coming.failure(package).map(|reason| Unpriced::Unfetched(reason.to_owned()));
    let listed = match &known.pricer {
        Some(Ok(opened)) => opened.priced(package, device),
        Some(Err(unfit)) => Err(unfit.clone()),
        None => machine.pricer.priced(package, device),
    };
    match listed {
        Ok(list) if list.forms.is_empty() => unfetched().map_or(Ok(list), Err),
        Ok(list) => Ok(list),
        Err(unfit) => Err(unfetched().unwrap_or(Unpriced::Unfit(unfit))),
    }
}

fn opens(machine: &Machine, package: &PackageAt) -> bool {
    let there = !package.folder.is_empty() && !machine.coming.awaited(package);
    there && machine.pricer.opening(package).is_some()
}

pub(crate) fn price(machine: &mut Machine, now: Moment, hosting: Hosting) {
    let listed = machine.registry.model(hosting.model).zip(machine.devices.get(&hosting.device));
    let unread = |known: &ModelKnown| known.pricer.is_none() && opens(machine, &known.package);
    let due = listed.filter(|(known, _)| !machine.coming.awaited(&known.package) && !unread(known));
    let Some((known, device)) = due else { return };
    let list = priced(machine, known, PackageOn { package: &known.package, device });
    list_anew(machine, now, FolderPriced { hosting, list });
}

fn list_anew(machine: &mut Machine, now: Moment, priced: FolderPriced) {
    let FolderPriced { hosting, list } = priced;
    machine.registry.list(hosting, list);
    machine.planner.supply(now, Supply::Anew { hosting });
    supply(machine, now, hosting);
}

pub(crate) fn supply(machine: &mut Machine, now: Moment, hosting: Hosting) {
    let alone = machine.registry.model(hosting.model).is_some_and(|known| known.package.kind != ModelKind::Lines);
    if !alone {
        return;
    }
    let priced = prices(&machine.registry, hosting);
    let supplied = priced.map_or(Supply::Unpriced { hosting }, |prices| Supply::Priced { hosting, prices });
    machine.planner.supply(now, supplied);
}

struct FolderPriced {
    hosting: Hosting,
    list: Result<ModelPriced, Unpriced>,
}

fn folder_priced(machine: &Machine, model: ModelId, package: &PackageAt) -> Vec<FolderPriced> {
    if machine.coming.awaited(package) {
        return Vec::new();
    }
    let Some(known) = machine.registry.model(model) else { return Vec::new() };
    let on = |(id, device): (&DeviceId, &DeviceRead)| FolderPriced {
        hosting: Hosting { model, device: *id },
        list: priced(machine, known, PackageOn { package, device }),
    };
    machine.devices.iter().map(on).collect()
}

fn stands_elsewhere(machine: &Machine, model: ModelId, package: &PackageAt) -> bool {
    let Some(known) = machine.registry.model(model).filter(|known| known.package.folder != package.folder) else {
        return false;
    };
    let at = |device| PackageOn { package: &known.package, device };
    let whole = |device| priced(machine, known, at(device)).is_ok_and(|list| !list.forms.is_empty());
    machine.coming.awaited(&known.package) || (known.listed() && machine.devices.values().any(whole))
}

fn serves_as_much(machine: &Machine, model: ModelId, lists: &[FolderPriced]) -> bool {
    let fits = |one: &FolderPriced| one.list.as_ref().is_ok_and(|list| !list.forms.is_empty());
    let served = |device| machine.registry.model(model).is_some_and(|known| known.serves(device));
    lists.iter().any(fits) && lists.iter().all(|one| fits(one) || !served(one.hosting.device))
}

fn everywhere(machine: &Machine, models: &[ModelId]) -> Vec<Hosting> {
    let on_each = |model: &ModelId| {
        let model = *model;
        machine.devices.keys().map(move |device| Hosting { model, device: *device })
    };
    models.iter().flat_map(on_each).collect()
}

fn follow(machine: &mut Machine, now: Moment, lines: ModelId, taken: FolderTaken) {
    let mut layouts = built_on(&machine.registry, lines);
    layouts.retain(|layout| *layout != lines);
    for hosting in everywhere(machine, &layouts) {
        match taken {
            FolderTaken::Anew => price(machine, now, hosting),
            FolderTaken::AsBefore => supply(machine, now, hosting),
        }
    }
}

pub(crate) fn open(machine: &mut Machine, out: &mut Vec<AgentEffect>) {
    let models: Vec<ModelId> = machine.registry.models().collect();
    for model in models {
        let begun = known_in(&mut machine.registry, model).and_then(|known| known.opening.begin());
        out.extend(begun.map(|package| AgentEffect::Open { model, package }));
    }
}

pub(crate) struct PackageOpened {
    pub(crate) model: ModelId,
    pub(crate) package: PackageAt,
    pub(crate) pricer: Result<Box<dyn Pricer>, Unfit>,
}

pub(crate) fn take_pricer(machine: &mut Machine, now: Moment, opened: PackageOpened) {
    let PackageOpened { model, package, pricer } = opened;
    let Some(known) = known_in(&mut machine.registry, model) else { return };
    known.pricer = Some(pricer);
    let next = known.opening.end();
    price_at(machine, now, model, &package);
    if let Some(told_since) = next {
        place(machine, now, model, &told_since);
    }
    machine.mark(Stale::Now);
}

pub(crate) fn place(machine: &mut Machine, now: Moment, model: ModelId, package: &PackageAt) {
    let unread = opens(machine, package);
    match known_in(&mut machine.registry, model) {
        Some(known) if unread && !matches!(known.pricer, Some(Ok(_))) => known.open_anew(package),
        _ => price_at(machine, now, model, package),
    }
}

fn price_at(machine: &mut Machine, now: Moment, model: ModelId, package: &PackageAt) {
    let guarded = stands_elsewhere(machine, model, package);
    let lists = if guarded { folder_priced(machine, model, package) } else { Vec::new() };
    let loads = serves_as_much(machine, model, &lists);
    let taken = if loads || !guarded { machine.registry.place(model, package) } else { FolderTaken::AsBefore };
    if taken == FolderTaken::Anew {
        for hosting in everywhere(machine, &built_on(&machine.registry, model)) {
            machine.planner.supply(now, Supply::Unpriced { hosting });
        }
    }
    if loads {
        for one in lists {
            list_anew(machine, now, one);
        }
    } else {
        for hosting in everywhere(machine, &[model]) {
            price(machine, now, hosting);
        }
    }
    follow(machine, now, model, taken);
}

pub(crate) struct Brought {
    pub(crate) package: ContentHash,
    pub(crate) failed: Option<String>,
}

pub(crate) fn await_files(machine: &mut Machine, package: ContentHash, folder: String) {
    machine.coming.begin(package, folder);
}

pub(crate) fn take_files(machine: &mut Machine, now: Moment, brought: Brought) {
    let Brought { package, failed } = brought;
    let Some(folder) = machine.coming.end(&package, failed) else { return };
    let models: Vec<ModelId> = machine.registry.models().collect();
    let lies = |known: &ModelKnown| known.package.hash == package && known.package.folder == folder;
    let held = |model: &ModelId| {
        let known = machine.registry.model(*model).filter(|known| lies(known))?;
        Some((*model, known.package.clone()))
    };
    let own: Vec<_> = models.iter().filter_map(held).collect();
    for (model, at) in own {
        place(machine, now, model, &at);
    }
    for hosting in everywhere(machine, &models) {
        supply(machine, now, hosting);
    }
    machine.mark(Stale::Now);
}
