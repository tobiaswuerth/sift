use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use sift_core::time::Moment;

use crate::hosting::{DeviceId, Hosting, MOST_HOSTED};
use crate::ledger::{DeviceLedger, recount, resize, taken};
use crate::prices::{Lodged, Prices, Quarters};
use crate::reckoning::Directive;
use crate::scales::{FreeRead, Stillness, temper, weigh};
use crate::weights::{DeviceOffer, FormWeight};

pub const MOST_DEVICES: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub enum Supply {
    Came { device: DeviceId, total: u64 },
    Went { device: DeviceId },
    Read { device: DeviceId, free: u64 },
    Priced { hosting: Hosting, prices: Prices },
    Unpriced { hosting: Hosting },
    Crowded { hosting: Hosting, size: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carry {
    Done,
    Unfunded,
    Moot,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ledgers {
    devices: BTreeMap<DeviceId, DeviceLedger>,
}

impl Ledgers {
    #[must_use]
    pub fn budgets(&self, now: Moment, horizon: Duration) -> BTreeMap<DeviceId, u64> {
        self.devices.iter().map(|(device, ledger)| (*device, ledger.budget(now, horizon))).collect()
    }

    #[must_use]
    pub fn short(&self) -> BTreeMap<DeviceId, u64> {
        self.devices.iter().map(|(device, ledger)| (*device, ledger.short())).collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lodgings {
    ledgers: Ledgers,
    hosted: BTreeMap<Hosting, Quarters>,
    scales: BTreeMap<DeviceId, Stillness>,
}

fn out(hosted: &BTreeMap<Hosting, Quarters>, hosting: Hosting) -> bool {
    hosted.get(&hosting).is_some_and(|quarters| quarters.lodged() == Lodged::Out)
}

fn exceed_on(hosted: &mut BTreeMap<Hosting, Quarters>, device: DeviceId, free: u64) {
    let there = hosted.iter().filter(|(hosting, _)| hosting.device == device);
    let refused = there.map(|(_, quarters)| quarters.weights.refused()).fold(0, u64::saturating_add);
    for (_, quarters) in hosted.iter_mut().filter(|(hosting, _)| hosting.device == device) {
        let beside = refused.saturating_sub(quarters.weights.refused());
        quarters.weights.exceed(free, beside);
    }
}

fn come(lodgings: &mut Lodgings, device: DeviceId, total: u64) {
    let room = lodgings.ledgers.devices.len() < MOST_DEVICES;
    match lodgings.ledgers.devices.get_mut(&device) {
        Some(ledger) => {
            if resize(ledger, total) {
                lodgings.scales.remove(&device);
            }
        }
        None if room => {
            lodgings.ledgers.devices.insert(device, DeviceLedger::new(total));
        }
        None => {}
    }
}

fn weigh_on(lodgings: &mut Lodgings, device: DeviceId, reading: FreeRead) {
    let Some(ledger) = lodgings.ledgers.devices.get_mut(&device) else { return };
    let room = lodgings.scales.len() < MOST_DEVICES || lodgings.scales.contains_key(&device);
    let Some(after) = Stillness::read(&lodgings.hosted, device, reading).filter(|_| room) else { return };
    let before = lodgings.scales.get(&device);
    if let Some(before) = before {
        exceed_on(&mut lodgings.hosted, device, before.least_free(&after));
    }
    let weighed = before.and_then(|before| weigh(&mut lodgings.hosted, before, &after));
    let tempered = temper(&mut lodgings.hosted, &after, taken(ledger, reading.bytes));
    weighed.into_iter().chain(tempered).for_each(|counted| recount(ledger, counted));
    lodgings.scales.insert(device, after);
}

fn leaving_on(hosted: &BTreeMap<Hosting, Quarters>, device: DeviceId) -> u64 {
    let leaving = |quarters: &Quarters| match quarters.lodged() {
        Lodged::Leaving { size } => quarters.weights.bytes(size),
        Lodged::Out | Lodged::Loading { .. } | Lodged::In { .. } => 0,
    };
    let there = hosted.iter().filter(|(hosting, _)| hosting.device == device);
    there.map(|(_, quarters)| leaving(quarters)).fold(0, u64::saturating_add)
}

fn read_on(lodgings: &mut Lodgings, device: DeviceId, reading: FreeRead) {
    weigh_on(lodgings, device, reading);
    let freeing = leaving_on(&lodgings.hosted, device);
    lodgings.ledgers.devices.entry(device).and_modify(|ledger| {
        ledger.read(reading.bytes, reading.at);
        ledger.free_soon(freeing);
    });
}

pub(crate) fn offer(lodgings: &mut Lodgings, now: Moment, horizon: Duration) {
    let moving: BTreeSet<DeviceId> =
        lodgings.quarters().filter(|at| at.quarters.lodged().moves()).map(|at| at.hosting.device).collect();
    for (hosting, quarters) in lodgings.hosted.iter_mut().filter(|(hosting, _)| !moving.contains(&hosting.device)) {
        let Some(ledger) = lodgings.ledgers.devices.get(&hosting.device) else { continue };
        let budget = ledger.budget(now, horizon);
        let lodged = quarters.lodged().size();
        quarters.weights.offer(&DeviceOffer { room: budget.saturating_add(ledger.tenth()), budget }, lodged);
    }
}

impl Lodgings {
    pub fn supply(&mut self, now: Moment, supply: Supply) {
        match supply {
            Supply::Came { device, total } => come(self, device, total),
            Supply::Went { device } => {
                self.ledgers.devices.remove(&device);
                self.scales.remove(&device);
                self.hosted.retain(|hosting, _| hosting.device != device);
            }
            Supply::Read { device, free } => read_on(self, device, FreeRead { at: now, bytes: free }),
            Supply::Priced { hosting, prices } => self.price(hosting, prices),
            Supply::Crowded { hosting, size } => {
                self.hosted.entry(hosting).and_modify(|quarters| quarters.weights.weigh(size, FormWeight::Refused));
            }
            Supply::Unpriced { hosting } => {
                if out(&self.hosted, hosting) {
                    self.hosted.remove(&hosting);
                }
            }
        }
    }

    fn price(&mut self, hosting: Hosting, prices: Prices) {
        let room = self.hosted.len() < MOST_HOSTED;
        match self.hosted.get_mut(&hosting) {
            Some(quarters) if quarters.lodged() == Lodged::Out => quarters.reprice(prices),
            None if room => {
                self.hosted.insert(hosting, Quarters::priced(prices));
            }
            Some(_) | None => {}
        }
    }

    pub fn clock(&mut self, hosting: Hosting, units: u64, took: Duration) -> Option<f64> {
        self.hosted.get_mut(&hosting)?.clock(units, took)
    }

    pub fn settle(&mut self, hosting: Hosting, now: Moment) -> Option<f64> {
        let quarters = self.hosted.get_mut(&hosting)?;
        let Lodged::Loading { size, .. } = quarters.lodged() else { return None };
        let bytes = quarters.weights.bytes(size);
        self.ledgers.devices.entry(hosting.device).and_modify(|ledger| ledger.take(bytes));
        quarters.settle(now)
    }

    pub fn vacate(&mut self, hosting: Hosting) {
        let Some(quarters) = self.hosted.get_mut(&hosting) else { return };
        let bytes = quarters.lodged().size().map_or(0, |size| quarters.weights.bytes(size));
        let ledger = self.ledgers.devices.get_mut(&hosting.device);
        match (quarters.lodged(), ledger) {
            (Lodged::In { .. }, Some(ledger)) => {
                ledger.give_back(bytes);
                ledger.free_soon(bytes);
            }
            (Lodged::Leaving { .. }, Some(ledger)) => ledger.give_back(bytes),
            (Lodged::Loading { .. }, Some(ledger)) => ledger.withdraw(bytes),
            (Lodged::Out, _) | (_, None) => {}
        }
        quarters.lodge(Lodged::Out);
    }

    pub fn carry(&mut self, directive: Directive, now: Moment) -> Carry {
        let hosting = directive.hosting();
        let Some(quarters) = self.hosted.get_mut(&hosting) else { return Carry::Moot };
        let ledger = self.ledgers.devices.get_mut(&hosting.device);
        match (directive, quarters.lodged()) {
            (Directive::Load { size, .. }, Lodged::Out) => {
                if !ledger.is_some_and(|ledger| ledger.grant(quarters.weights.bytes(size))) {
                    return Carry::Unfunded;
                }
                quarters.lodge(Lodged::Loading { size, since: now });
                Carry::Done
            }
            (Directive::Unload { .. }, Lodged::In { size }) => {
                let bytes = quarters.weights.bytes(size);
                quarters.lodge(Lodged::Leaving { size });
                self.ledgers.devices.entry(hosting.device).and_modify(|held| held.free_soon(bytes));
                Carry::Done
            }
            (Directive::Load { .. }, Lodged::Loading { .. } | Lodged::In { .. } | Lodged::Leaving { .. })
            | (Directive::Unload { .. }, Lodged::Out | Lodged::Loading { .. } | Lodged::Leaving { .. }) => Carry::Moot,
        }
    }

    #[must_use]
    pub fn bytes(&self, hosting: Hosting) -> u64 {
        let held = self.hosted.get(&hosting);
        held.and_then(|quarters| Some(quarters.weights.bytes(quarters.lodged().size()?))).unwrap_or(0)
    }

    pub fn quarters(&self) -> impl Iterator<Item = QuartersAt<'_>> {
        self.hosted.iter().map(|(hosting, quarters)| QuartersAt { hosting: *hosting, quarters })
    }

    #[must_use]
    pub fn staying(&self) -> BTreeMap<Hosting, u32> {
        self.quarters().filter_map(|lodging| Some((lodging.hosting, lodging.quarters.lodged().staying()?))).collect()
    }

    #[must_use]
    pub const fn ledgers(&self) -> &Ledgers {
        &self.ledgers
    }
}

#[derive(Clone, Copy)]
pub struct QuartersAt<'a> {
    pub hosting: Hosting,
    pub quarters: &'a Quarters,
}
