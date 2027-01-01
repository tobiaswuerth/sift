use std::collections::{BTreeMap, BTreeSet};

use crate::hosting::{DeviceId, Hosting, ModelId};
use crate::lodgings::{Lodgings, QuartersAt};
use crate::prices::{Lodged, Quarters, of_search};
use crate::situation::{Footing, Situation};

const OF_SEARCH: u8 = 2;

pub(crate) fn short_beyond(lodgings: &Lodgings, draining: &BTreeSet<Hosting>) -> BTreeMap<DeviceId, u64> {
    let mut short = lodgings.ledgers().short();
    for leaving in draining {
        let lacking = short.entry(leaving.device).or_insert(0);
        *lacking = lacking.saturating_sub(lodgings.bytes(*leaving));
    }
    short
}

fn own_making(lodgings: &Lodgings, device: DeviceId, lacking: u64) -> bool {
    let there =
        || lodgings.quarters().filter(|lodging| lodging.hosting.device == device).map(|lodging| lodging.quarters);
    let past_price = |quarters: &Quarters| {
        quarters
            .lodged()
            .size()
            .map_or(0, |size| quarters.weights.bytes(size).saturating_sub(quarters.weights.told(size)))
    };
    let loading = there().any(|quarters| matches!(quarters.lodged(), Lodged::Loading { .. }));
    loading || there().map(past_price).fold(0, u64::saturating_add) >= lacking
}

fn work_lands(lodgings: &Lodgings, situation: &Situation, device: DeviceId) -> bool {
    let there = lodgings.quarters().filter(|lodging| lodging.hosting.device == device);
    there.filter(|lodging| !of_search(lodging.quarters)).any(|one| situation.untried.contains(&one.hosting))
}

pub(crate) fn bears_shortage(lodgings: &Lodgings, situation: &Situation, leaver: &Leaver, lacking: u64) -> bool {
    let device = leaver.hosting.device;
    let searched = leaver.class >= OF_SEARCH;
    (leaver.owed_call && own_making(lodgings, device, lacking)) || (searched && work_lands(lodgings, situation, device))
}

pub(crate) struct Leaver {
    pub(crate) class: u8,
    pub(crate) engaged: bool,
    owed_call: bool,
    load: f64,
    pub(crate) hosting: Hosting,
    pub(crate) bytes: u64,
}

fn leaver(situation: &Situation, lodging: QuartersAt<'_>) -> Option<Leaver> {
    let hosting = lodging.hosting;
    let Lodged::In { size } = lodging.quarters.lodged() else { return None };
    let footing = situation.footing(hosting, size)?;
    let run = situation
        .backlogs
        .get(&hosting.model)
        .map_or(0.0, |backlog| sift_core::num::real(backlog.units) * footing.each);
    let idle = situation.backlogs.get(&hosting.model).is_none_or(|backlog| backlog.units == 0);
    let class = if situation.pressing.contains(&hosting.model) {
        3
    } else if situation.wanted.contains(&hosting.model) {
        OF_SEARCH
    } else {
        u8::from(!idle)
    };
    Some(Leaver {
        class,
        engaged: situation.engaged.contains(&hosting),
        owed_call: !idle && situation.untried.contains(&hosting),
        load: run / sift_core::num::real(footing.bytes.max(1)),
        hosting,
        bytes: footing.bytes,
    })
}

pub(crate) fn leavers(lodgings: &Lodgings, situation: &Situation) -> Vec<Leaver> {
    let mut ranked: Vec<Leaver> = lodgings.quarters().filter_map(|lodging| leaver(situation, lodging)).collect();
    ranked.sort_by(|one, other| {
        let order = one.class.cmp(&other.class).then(one.engaged.cmp(&other.engaged));
        order.then(one.load.total_cmp(&other.load)).then(one.hosting.cmp(&other.hosting))
    });
    ranked
}

fn finds_no_card(situation: &Situation, model: ModelId) -> bool {
    let waits = situation.backlogs.get(&model).is_some_and(|backlog| backlog.units > 0);
    waits && !situation.loaded.keys().any(|copy| copy.model == model && copy.on_card())
}

fn weighed_too_light(lodgings: &Lodgings, situation: &Situation, device: DeviceId) -> u64 {
    let there = lodgings.quarters().filter(|lodging| lodging.hosting.device == device);
    let lacking = there.filter(|lodging| !situation.has_use_of(lodging.hosting.model)).filter_map(|idle| {
        let weights = &idle.quarters.weights;
        let size = idle.quarters.lodged().size()?;
        Some(weights.told(size).saturating_sub(weights.bytes(size)))
    });
    lacking.fold(0, u64::saturating_add)
}

fn in_doubt(lodgings: &Lodgings, situation: &Situation, device: DeviceId) -> bool {
    let (budget, kept) = (situation.budget(device), situation.kept_on(device));
    let doubt = weighed_too_light(lodgings, situation, device);
    let lacks = |footings: &[Footing]| {
        let lightest = footings.iter().map(|footing| footing.bytes.saturating_add(kept)).min();
        lightest.is_some_and(|needs| needs > budget && needs <= budget.saturating_add(doubt))
    };
    let mut there = situation.footings.iter().filter(|(hosting, _)| hosting.device == device);
    there.any(|(hosting, footings)| finds_no_card(situation, hosting.model) && lacks(footings))
}

pub(crate) fn doubted(lodgings: &Lodgings, situation: &Situation) -> BTreeSet<DeviceId> {
    let devices = lodgings.ledgers().devices.keys().copied();
    devices.filter(|device| in_doubt(lodgings, situation, *device)).collect()
}
