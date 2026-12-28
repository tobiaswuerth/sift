use sift_plan::hosting::{DeviceId, Hosting, ModelId};
use sift_plan::ledger::KEPT_FREE;

use crate::known::{DeviceQuote, DeviceRead, ModelKnown, Unpriced};
use crate::machine::{Machine, Stands};

pub(crate) const AND: &str = "; ";

#[derive(Clone, Copy)]
enum ModelPart {
    Itself,
    Lines,
}

impl ModelPart {
    const fn named(self) -> &'static str {
        match self {
            Self::Itself => "it",
            Self::Lines => "its lines model",
        }
    }
}

enum Hindrance<'a> {
    Unpriced { part: ModelPart, why: &'a Unpriced },
    Formless { part: ModelPart },
    Struck,
    Large { least: u64, most: u64 },
}

struct HinderedOn<'a> {
    device: &'a DeviceRead,
    hindrance: Hindrance<'a>,
}

fn unlisted(known: &ModelKnown, device: DeviceId, part: ModelPart) -> Option<Hindrance<'_>> {
    let there = known.tried.get(&device)?;
    match &there.quote {
        DeviceQuote::Unpriced(why) => Some(Hindrance::Unpriced { part, why }),
        DeviceQuote::Listed(list) if !list.forms.is_empty() => None,
        DeviceQuote::Listed(_) if there.struck.is_some() => Some(Hindrance::Struck),
        DeviceQuote::Listed(_) => Some(Hindrance::Formless { part }),
    }
}

fn hindered(machine: &Machine, model: ModelId, device: DeviceId) -> Option<HinderedOn<'_>> {
    let known = machine.registry.model(model)?;
    let read = machine.devices.get(&device)?;
    let lines = || machine.registry.model(known.beside?);
    let large = || {
        let most = read.total.saturating_sub(read.total / KEPT_FREE);
        let prices = machine.registry.prices(Hosting { model, device })?;
        let least = prices.sizes.iter().map(|price| price.bytes).min()?;
        (least > most).then_some(Hindrance::Large { least, most })
    };
    let hindrance = unlisted(known, device, ModelPart::Itself)
        .or_else(|| unlisted(lines()?, device, ModelPart::Lines))
        .or_else(large)?;
    Some(HinderedOn { device: read, hindrance })
}

fn told(hindered: &HinderedOn<'_>) -> Option<String> {
    let name = &hindered.device.name;
    match hindered.hindrance {
        Hindrance::Unpriced { part: ModelPart::Itself, why } => Some(why.to_string()),
        Hindrance::Unpriced { part: ModelPart::Lines, why } => {
            Some(format!("{name} cannot run its lines model: {why}"))
        }
        Hindrance::Formless { part } => Some(format!("there is no form of {} for {name}", part.named())),
        Hindrance::Struck => None,
        Hindrance::Large { least, most } => Some(format!(
            "{name} is too small for it: it takes at least {least} bytes, and beyond the tenth kept free {name} has {most}"
        )),
    }
}

fn wrong_with_files(hindered: &[HinderedOn<'_>]) -> Option<String> {
    let formless = |one: &&HinderedOn<'_>| matches!(one.hindrance, Hindrance::Formless { .. });
    let mut whys = hindered
        .iter()
        .filter(|one| !formless(one))
        .map(|one| if let Hindrance::Unpriced { why, .. } = one.hindrance { Some(why.to_string()) } else { None });
    let first = whys.next()??;
    whys.all(|why| why.as_ref() == Some(&first)).then_some(first)
}

pub(crate) fn failures(machine: &Machine, model: ModelId) -> Vec<String> {
    let Some(known) = machine.registry.model(model) else { return Vec::new() };
    let failure = |device: &DeviceRead| {
        let reason = known.tried.get(&device.id())?.failed()?;
        Some(format!("{} could not load it: {reason}", device.name))
    };
    machine.devices.values().filter_map(failure).collect()
}

pub(crate) fn coming(machine: &Machine, model: ModelId) -> bool {
    let Some(known) = machine.registry.model(model) else { return false };
    let beside = known.beside.and_then(|beside| machine.registry.model(beside));
    [Some(known), beside].into_iter().flatten().any(|one| machine.coming.awaited(&one.package))
}

fn stays(machine: &Machine, model: ModelId) -> bool {
    let mut hosted = machine.workers.values().filter_map(|seat| seat.hosted.get(&model));
    hosted.any(|hosted| hosted.stands != Stands::Leaving)
}

pub(crate) fn unable(machine: &Machine, model: ModelId) -> Option<String> {
    if machine.devices.is_empty() || coming(machine, model) || stays(machine, model) {
        return None;
    }
    let devices = machine.devices.keys();
    let hindered = devices.map(|device| hindered(machine, model, *device)).collect::<Option<Vec<_>>>()?;
    let mut said = failures(machine, model);
    if let Some(why) = wrong_with_files(&hindered).filter(|_| said.is_empty()) {
        return Some(why);
    }
    for sentence in hindered.iter().filter_map(told) {
        if !said.contains(&sentence) {
            said.push(sentence);
        }
    }
    Some(said.join(AND))
}
