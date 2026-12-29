use sift_core::hash::ContentHash;
use sift_core::time::Moment;
use sift_model::priced::ModelPriced;
use sift_plan::hosting::{DeviceId, Hosting, ModelId};
use sift_plan::lodgings::Supply;
use sift_proto::asks::PackageAt;
use sift_proto::worker::ModelKind;

use crate::known::{DeviceRead, FolderTaken, ModelKnown, Unpriced, built_on};
use crate::machine::{Machine, Stale};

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
    let priced = machine.registry.prices(hosting);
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
    let on = |(id, device): (&DeviceId, &DeviceRead)| FolderPriced {
        hosting: Hosting { model, device: *id },
        list: priced(machine, package, device),
    };
    machine.devices.iter().map(on).collect()
}

fn stands_elsewhere(machine: &Machine, model: ModelId, package: &PackageAt) -> bool {
    let Some(known) = machine.registry.model(model).filter(|known| known.package.folder != package.folder) else {
        return false;
    };
    let whole = |device| priced(machine, &known.package, device).is_ok_and(|list| !list.forms.is_empty());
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

pub(crate) fn place(machine: &mut Machine, now: Moment, model: ModelId, package: &PackageAt) {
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
    let held = |model: &ModelId| machine.registry.model(*model).is_some_and(lies);
    let own: Vec<ModelId> = models.iter().copied().filter(held).collect();
    for hosting in everywhere(machine, &own) {
        price(machine, now, hosting);
    }
    for hosting in everywhere(machine, &models) {
        supply(machine, now, hosting);
    }
    machine.mark(Stale::Now);
}
