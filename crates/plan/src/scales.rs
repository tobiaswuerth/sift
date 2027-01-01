use std::collections::BTreeMap;

use sift_core::time::Moment;

use crate::hosting::{DeviceId, Hosting, MOST_HOSTED};
use crate::ledger::Recount;
use crate::prices::{Lodged, Quarters, of_search};
use crate::weights::{FormWeight, asked_alone, measured_or_told};

type HostedQuarters = BTreeMap<Hosting, Quarters>;

#[derive(Clone, Copy)]
pub(crate) struct FreeRead {
    pub(crate) at: Moment,
    pub(crate) bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LodgedForm {
    hosting: Hosting,
    size: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stillness {
    at: Moment,
    free: u64,
    lodged: Vec<LodgedForm>,
}

impl Stillness {
    pub(crate) fn read(hosted: &HostedQuarters, device: DeviceId, reading: FreeRead) -> Option<Self> {
        let mut still = Self { at: reading.at, free: reading.bytes, lodged: Vec::new() };
        for (hosting, quarters) in hosted.iter().filter(|(hosting, _)| hosting.device == device) {
            match quarters.lodged() {
                Lodged::In { size } => still.lodged.push(LodgedForm { hosting: *hosting, size }),
                Lodged::Out => {}
                Lodged::Loading { .. } | Lodged::Leaving { .. } => return None,
            }
        }
        still.lodged.truncate(MOST_HOSTED);
        Some(still)
    }

    pub(crate) fn free_since(&self, moved: Moment) -> Option<u64> {
        (self.at >= moved).then_some(self.free)
    }

    pub(crate) const fn leaves(&self, bytes: u64) -> bool {
        self.free >= bytes
    }

    pub(crate) fn least_free(&self, other: &Self) -> u64 {
        self.free.min(other.free)
    }

    pub(crate) fn accompanied(&self, hosted: &HostedQuarters, hosting: Hosting) -> bool {
        self.lodged.iter().any(|form| form.hosting != hosting && !kept_from(hosted, hosting, form.hosting))
    }

    pub(crate) fn emptied_for(&self, hosted: &HostedQuarters, hosting: Hosting) -> u64 {
        let leaves = self.lodged.iter().filter(|form| !kept_from(hosted, hosting, form.hosting));
        let held = |form: &LodgedForm| Some(measured_or_told(&hosted.get(&form.hosting)?.weights, form.size));
        leaves.filter_map(held).fold(self.free, u64::saturating_add)
    }

    fn beyond(&self, other: &Self) -> Vec<LodgedForm> {
        self.lodged.iter().filter(|form| !other.lodged.contains(form)).copied().collect()
    }
}

fn kept_from(hosted: &HostedQuarters, hosting: Hosting, other: Hosting) -> bool {
    !hosted.get(&hosting).is_some_and(of_search) && hosted.get(&other).is_some_and(|quarters| quarters.kept)
}

fn beside(hosted: &HostedQuarters, hosting: Hosting) -> impl Iterator<Item = Hosting> {
    hosted.keys().copied().filter(move |other| *other != hosting && other.device == hosting.device)
}

pub(crate) fn tell_each<Seen>(
    hosted: &mut HostedQuarters,
    device: DeviceId,
    see: impl Fn(&HostedQuarters, Hosting) -> Seen,
    tell: impl Fn(&mut Quarters, Seen),
) {
    let there = hosted.keys().copied().filter(|hosting| hosting.device == device);
    let seen: Vec<Seen> = there.map(|hosting| see(hosted, hosting)).collect();
    let told = hosted.iter_mut().filter(|(hosting, _)| hosting.device == device);
    told.zip(seen).for_each(|((_, quarters), one)| tell(quarters, one));
}

pub(crate) fn accompanied(hosted: &HostedQuarters, hosting: Hosting) -> bool {
    let lies = |other| hosted.get(&other).is_some_and(|quarters| quarters.lodged() != Lodged::Out);
    beside(hosted, hosting).any(|other| lies(other) && !kept_from(hosted, hosting, other))
}

pub(crate) fn kept_beside(hosted: &HostedQuarters, hosting: Hosting) -> u64 {
    let kept = beside(hosted, hosting).filter(|other| kept_from(hosted, hosting, *other));
    let held = kept.filter_map(|other| {
        let quarters = hosted.get(&other)?;
        Some(quarters.weights.bytes(quarters.lodged().size()?))
    });
    held.fold(0, u64::saturating_add)
}

pub(crate) fn leaving_on(hosted: &HostedQuarters, device: DeviceId) -> u64 {
    let leaving = |quarters: &Quarters| match quarters.lodged() {
        Lodged::Leaving { size } => quarters.weights.bytes(size),
        Lodged::Out | Lodged::Loading { .. } | Lodged::In { .. } => 0,
    };
    let there = hosted.iter().filter(|(hosting, _)| hosting.device == device);
    there.map(|(_, quarters)| leaving(quarters)).fold(0, u64::saturating_add)
}

pub(crate) fn together(hosted: &HostedQuarters, hosting: Hosting, size: u32) -> Option<u64> {
    let weight = |quarters: &Quarters, form| measured_or_told(&quarters.weights, form);
    let own = hosted.get(&hosting).map(|quarters| weight(quarters, size)).filter(|own| *own > 0)?;
    let holds = |quarters: &Quarters| match quarters.lodged() {
        Lodged::Out | Lodged::Loading { began: None, .. } => 0,
        Lodged::Loading { size: held, .. } | Lodged::In { size: held } | Lodged::Leaving { size: held } => {
            weight(quarters, held)
        }
    };
    let others = beside(hosted, hosting).filter_map(|other| hosted.get(&other));
    Some(others.map(holds).fold(own, u64::saturating_add))
}

fn known(hosted: &HostedQuarters, forms: &[LodgedForm]) -> u64 {
    let bytes = forms.iter().filter_map(|form| Some(hosted.get(&form.hosting)?.weights.bytes(form.size)));
    bytes.fold(0, u64::saturating_add)
}

fn share(part: u64, whole: u64, held: u64) -> u64 {
    let shared = u128::from(part).saturating_mul(u128::from(held)).checked_div(u128::from(whole));
    shared.and_then(|bytes| u64::try_from(bytes).ok()).unwrap_or(part)
}

fn attribute(hosted: &mut HostedQuarters, forms: &[LodgedForm], held: u64) {
    let (mut whole, mut unshared) = (known(hosted, forms), held);
    for form in forms {
        let Some(quarters) = hosted.get_mut(&form.hosting) else { continue };
        let part = quarters.weights.bytes(form.size);
        let shared = share(part, whole, unshared);
        whole = whole.saturating_sub(part);
        unshared = unshared.saturating_sub(shared);
        let weight = if forms.len() == 1 { FormWeight::Weighed(held) } else { FormWeight::Shared(shared) };
        quarters.weights.weigh(form.size, weight);
    }
}

fn lighten(hosted: &mut HostedQuarters, left: LodgedForm, returned: u64) {
    let Some(quarters) = hosted.get_mut(&left.hosting) else { return };
    let held = quarters.weights.bytes(left.size);
    if returned <= held && held < u64::MAX && !asked_alone(&quarters.weights, left.size) {
        let least = quarters.weights.told(left.size).min(held);
        quarters.weights.weigh(left.size, FormWeight::Weighed(returned.max(least)));
    }
}

pub(crate) fn weigh(hosted: &mut HostedQuarters, before: &Stillness, after: &Stillness) -> Option<Recount> {
    let (landed, left) = (after.beyond(before), before.beyond(after));
    let alone = landed.len().saturating_add(left.len()) == 1;
    let weighed = |form: &LodgedForm| hosted.get(&form.hosting).is_some_and(|held| held.weights.weighed(form.size));
    let open = |forms: &[LodgedForm]| -> Vec<LodgedForm> {
        forms.iter().filter(|form| alone || !weighed(form)).copied().collect()
    };
    let (came, went) = (open(&landed), open(&left));
    let settled =
        |forms: &[LodgedForm], unsure: &[LodgedForm]| known(hosted, forms).saturating_sub(known(hosted, unsure));
    let gained = before.free.saturating_add(settled(&left, &went));
    let given = after.free.saturating_add(settled(&landed, &came));
    if went.is_empty() {
        let (reckoned, held) = (known(hosted, &came), gained.saturating_sub(given));
        if came.is_empty() || held == 0 || held == reckoned {
            return None;
        }
        attribute(hosted, &came, held);
        return Some(Recount { known: reckoned, held, since: before.at });
    }
    if let ([], [form]) = (came.as_slice(), went.as_slice()) {
        lighten(hosted, *form, given.saturating_sub(gained));
    }
    None
}

pub(crate) fn temper(hosted: &mut HostedQuarters, still: &Stillness, taken: u64) -> Option<Recount> {
    let held = known(hosted, &still.lodged);
    let mut over = held.checked_sub(taken).filter(|over| *over > 0)?;
    for (hosting, quarters) in hosted.iter_mut() {
        let Some(form) = still.lodged.iter().find(|form| form.hosting == *hosting) else { continue };
        let bytes = quarters.weights.bytes(form.size);
        let past = bytes.saturating_sub(quarters.weights.told(form.size)).min(over);
        over = over.saturating_sub(past);
        if past > 0 {
            quarters.weights.weigh(form.size, FormWeight::Shared(bytes.saturating_sub(past)));
        }
    }
    Some(Recount { known: held, held: taken.saturating_add(over), since: still.at })
}
