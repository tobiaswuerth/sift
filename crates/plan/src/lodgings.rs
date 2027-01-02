use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use sift_core::time::Moment;

use crate::hosting::{DeviceId, Hosting, MOST_HOSTED};
use crate::hung::LoadNews;
use crate::ledger::{
    DeviceRoom, FormRoom, Ledgers, MOST_DEVICES, Recount, forget_overfull, missing_now, most_together, move_at,
    moved_at, note_overfull, outdated, recount, resize, room_within, shows_nothing, taken, unread,
};
use crate::prices::{Lodged, Prices, Quarters, Strait, group_of, pause_over, prove, turn_of};
use crate::reckoning::Directive;
use crate::scales::{FreeRead, Stillness, accompanied, kept_beside, leaving_on, tell_each, temper, together, weigh};
use crate::weights::{
    ShortStay, StayEnd, StayRead, StayShown, end_stay, find_fitting, forget_marks, forget_notes, measured_or_told,
    read_marks, refuse, room_for, shown,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Supply {
    Came { device: DeviceId, total: u64 },
    Went { device: DeviceId },
    Read { device: DeviceId, free: u64 },
    Priced { hosting: Hosting, prices: Prices },
    Unpriced { hosting: Hosting },
    Crowded { hosting: Hosting, size: u32 },
    Anew { hosting: Hosting },
    Moved { device: DeviceId },
    Unread { device: DeviceId },
    Strained { hosting: Hosting },
}

pub(crate) struct FormWanted {
    pub(crate) hosting: Hosting,
    pub(crate) size: u32,
    pub(crate) now: Moment,
    pub(crate) horizon: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carry {
    Done,
    Unfunded,
    Moot,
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
    match lodgings.ledgers.devices.get_mut(&device) {
        Some(ledger) => {
            if resize(ledger, total) {
                lodgings.scales.remove(&device);
                let there = lodgings.hosted.iter_mut().filter(|(hosting, _)| hosting.device == device);
                there.for_each(|(_, quarters)| forget_notes(&mut quarters.weights));
            }
        }
        None => lodgings.ledgers.open(device, total),
    }
}

fn weigh_on(lodgings: &mut Lodgings, device: DeviceId, reading: FreeRead) {
    let Some(ledger) = lodgings.ledgers.devices.get_mut(&device) else { return };
    let spare = lodgings.scales.len() < MOST_DEVICES || lodgings.scales.contains_key(&device);
    let Some(after) = Stillness::read(&lodgings.hosted, device, reading).filter(|_| spare) else { return };
    let before = lodgings.scales.get(&device);
    if let Some(before) = before {
        exceed_on(&mut lodgings.hosted, device, before.least_free(&after));
    }
    let weighed = before.and_then(|before| weigh(&mut lodgings.hosted, before, &after));
    let tempered = temper(&mut lodgings.hosted, &after, taken(ledger, reading.bytes));
    weighed.into_iter().chain(tempered).for_each(|counted| recount(ledger, counted));
    read_marks_on(&mut lodgings.hosted, device, &after);
    if after.leaves(ledger.tenth()) {
        let counted = fit_on(&mut lodgings.hosted, device, moved_at(ledger));
        if counted.known != counted.held {
            recount(ledger, counted);
        }
    }
    lodgings.scales.insert(device, after);
}

fn read_marks_on(hosted: &mut BTreeMap<Hosting, Quarters>, device: DeviceId, still: &Stillness) {
    let emptied = |there: &BTreeMap<Hosting, Quarters>, hosting| still.emptied_for(there, hosting);
    tell_each(hosted, device, emptied, |quarters, free| {
        let lodged = quarters.lodged().size();
        read_marks(&mut quarters.weights, free, lodged);
    });
}

fn fit_on(hosted: &mut BTreeMap<Hosting, Quarters>, device: DeviceId, since: Moment) -> Recount {
    let mut counted = Recount { known: 0, held: 0, since };
    for (_, quarters) in hosted.iter_mut().filter(|(hosting, _)| hosting.device == device) {
        let Some(size) = quarters.lodged().size() else { continue };
        counted.known = counted.known.saturating_add(quarters.weights.bytes(size));
        find_fitting(&mut quarters.weights, size);
        quarters.reading = StayRead::Fitting;
        counted.held = counted.held.saturating_add(quarters.weights.bytes(size));
    }
    counted
}

fn shown_of(quarters: &Quarters) -> StayShown {
    shown(&quarters.weights, quarters.lodged().size().unwrap_or(0), quarters.reading)
}

fn note_free(lodgings: &mut Lodgings, device: DeviceId, reading: FreeRead) {
    let freeing = leaving_on(&lodgings.hosted, device);
    let Some(ledger) = lodgings.ledgers.devices.get_mut(&device) else { return };
    ledger.read(reading.bytes, reading.at);
    ledger.free_soon(freeing);
    let missing = missing_now(ledger);
    if missing > 0 {
        tell_each(&mut lodgings.hosted, device, accompanied, |quarters, beside| {
            let shown = shown_of(quarters);
            quarters.strait = Some(Strait { missing, beside, lost_a_call: false, shown });
        });
    }
}

fn read_on(lodgings: &mut Lodgings, device: DeviceId, reading: FreeRead) {
    if lodgings.ledgers.devices.get(&device).is_some_and(|ledger| outdated(ledger, reading.at)) {
        return;
    }
    weigh_on(lodgings, device, reading);
    note_free(lodgings, device, reading);
}

fn unread_on(lodgings: &mut Lodgings, device: DeviceId) {
    lodgings.ledgers.devices.entry(device).and_modify(unread);
    lodgings.scales.remove(&device);
}

pub(crate) fn room_on(lodgings: &Lodgings, wanted: &FormWanted) -> FormRoom {
    let FormWanted { hosting, size, now, horizon } = *wanted;
    let quarters = lodgings.hosted.get(&hosting).filter(|quarters| quarters.lodged() == Lodged::Out);
    let ledger = lodgings.ledgers.devices.get(&hosting.device);
    let room = ledger.and_then(|ledger| room_within(ledger, now, horizon));
    quarters.zip(room).map_or(FormRoom::Enough, |(quarters, room)| room_for(&quarters.weights, size, room))
}

pub(crate) fn held_on(lodgings: &Lodgings, hosting: Hosting) -> u64 {
    let held = |quarters: &Quarters| Some(measured_or_told(&quarters.weights, quarters.lodged().size()?));
    lodgings.hosted.get(&hosting).and_then(held).unwrap_or(0)
}

pub(crate) fn strained_on(lodgings: &Lodgings, device: DeviceId) -> bool {
    lodgings.ledgers.devices.get(&device).is_some_and(|ledger| missing_now(ledger) > 0)
}

fn stay_ended(lodgings: &Lodgings, hosting: Hosting) -> Option<StayEnd> {
    let quarters = lodgings.hosted.get(&hosting)?;
    let ledger = lodgings.ledgers.devices.get(&hosting.device)?;
    let ended = |missing: u64, shown: StayShown, beside: bool| {
        let stay = ShortStay { before: quarters.free_before, missing, shown };
        if beside { StayEnd::ShortBeside } else { StayEnd::ShortAlone(stay) }
    };
    if ledger.short() > 0 {
        let read = lodgings.scales.get(&hosting.device);
        let read_beside = read.is_some_and(|still| still.accompanied(&lodgings.hosted, hosting));
        let beside = read_beside || accompanied(&lodgings.hosted, hosting);
        return Some(ended(ledger.short(), shown_of(quarters), beside));
    }
    if missing_now(ledger) > 0 {
        return Some(StayEnd::ShortBeside);
    }
    let strait = quarters.strait.filter(|strait| strait.lost_a_call)?;
    Some(ended(strait.missing, strait.shown, strait.beside))
}

pub(crate) fn offer(lodgings: &mut Lodgings, kept: &BTreeSet<Hosting>, now: Moment, horizon: Duration) {
    lodgings.hosted.iter_mut().for_each(|(hosting, quarters)| quarters.kept = kept.contains(hosting));
    let moving: BTreeSet<DeviceId> =
        lodgings.quarters().filter(|at| at.quarters.lodged().moves()).map(|at| at.hosting.device).collect();
    for (device, ledger) in lodgings.ledgers.devices.iter().filter(|(device, _)| !moving.contains(device)) {
        let room = room_within(ledger, now, horizon).unwrap_or(DeviceRoom { free: 0, total: 0 });
        tell_each(&mut lodgings.hosted, *device, kept_beside, |quarters, held| {
            let lodged = quarters.lodged().size();
            quarters.weights.offer(room.without(held), lodged);
        });
    }
}

fn price(lodgings: &mut Lodgings, hosting: Hosting, prices: Prices) {
    let spare = lodgings.hosted.len() < MOST_HOSTED;
    match lodgings.hosted.get_mut(&hosting) {
        Some(quarters) if quarters.lodged() == Lodged::Out => quarters.reprice(prices),
        None if spare => {
            lodgings.hosted.insert(hosting, Quarters::priced(prices));
        }
        Some(_) | None => {}
    }
}

fn crowd(lodgings: &mut Lodgings, hosting: Hosting, size: u32) {
    let together = together(&lodgings.hosted, hosting, size);
    lodgings.hosted.entry(hosting).and_modify(|quarters| refuse(&mut quarters.weights, size));
    let ledger = lodgings.ledgers.devices.get_mut(&hosting.device).filter(|ledger| shows_nothing(ledger));
    if let Some((ledger, together)) = ledger.zip(together) {
        note_overfull(ledger, together);
    }
}

fn name_anew(quarters: &mut Quarters) {
    let lodged = quarters.lodged();
    quarters.stay_end = lodged.moves().then_some(StayEnd::Forgotten);
    forget_marks(&mut quarters.weights, lodged.size());
}

fn unprice(lodgings: &mut Lodgings, hosting: Hosting) {
    if out(&lodgings.hosted, hosting) {
        lodgings.hosted.remove(&hosting);
    }
}

fn lose_a_call(quarters: &mut Quarters) {
    quarters.strait = quarters.strait.map(|strait| Strait { lost_a_call: true, ..strait });
}

fn place_behind(lodgings: &Lodgings, hosting: Hosting) -> u32 {
    let group = lodgings.hosted.get(&hosting).map(group_of);
    let beside = lodgings.hosted.iter().filter(|(other, quarters)| {
        **other != hosting && other.device == hosting.device && Some(group_of(quarters)) == group
    });
    let places = beside.filter_map(|(_, quarters)| Some(turn_of(quarters)?.place));
    places.max().map_or(0, |last| last.saturating_add(1))
}

pub(crate) fn work(lodgings: &mut Lodgings, hosting: Hosting, units: u64, took: Option<Duration>) -> Option<f64> {
    if let Some(took) = took {
        return lodgings.clock(hosting, units, took);
    }
    lodgings.hosted.entry(hosting).and_modify(prove);
    None
}

pub(crate) fn pauses_over(lodgings: &mut Lodgings, now: Moment) -> bool {
    lodgings.hosted.values_mut().filter_map(|quarters| pause_over(quarters, now).then_some(())).count() > 0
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
            Supply::Unread { device } => unread_on(self, device),
            Supply::Moved { device } => {
                self.ledgers.devices.entry(device).and_modify(|ledger| move_at(ledger, now));
            }
            Supply::Priced { hosting, prices } => price(self, hosting, prices),
            Supply::Unpriced { hosting } => unprice(self, hosting),
            Supply::Crowded { hosting, size } => crowd(self, hosting, size),
            Supply::Strained { hosting } => {
                self.hosted.entry(hosting).and_modify(lose_a_call);
            }
            Supply::Anew { hosting } => {
                self.hosted.entry(hosting).and_modify(name_anew);
                self.ledgers.devices.entry(hosting.device).and_modify(forget_overfull);
            }
        }
    }

    pub fn clock(&mut self, hosting: Hosting, units: u64, took: Duration) -> Option<f64> {
        self.hosted.get_mut(&hosting)?.clock(units, took)
    }

    pub fn hear_load(&mut self, hosting: Hosting, now: Moment, news: LoadNews) {
        let Some(quarters) = self.hosted.get_mut(&hosting) else { return };
        match news {
            LoadNews::Began => quarters.lodge(quarters.lodged().begun(now)),
            LoadNews::Prepares => quarters.prepares = true,
            LoadNews::Failed => quarters.fail(now),
        }
    }

    pub fn settle(&mut self, hosting: Hosting, now: Moment) -> Option<f64> {
        let Lodged::Loading { size, .. } = self.hosted.get(&hosting)?.lodged() else { return None };
        let together = together(&self.hosted, hosting, size).unwrap_or(0);
        let quarters = self.hosted.get_mut(&hosting)?;
        let bytes = quarters.weights.bytes(size);
        self.ledgers.devices.entry(hosting.device).and_modify(|ledger| {
            ledger.take(bytes);
            move_at(ledger, now);
            if together > most_together(ledger) {
                forget_overfull(ledger);
            }
        });
        quarters.settle(now)
    }

    pub fn vacate(&mut self, hosting: Hosting, now: Moment) {
        let lost = stay_ended(self, hosting);
        let Some(ledger) = self.ledgers.devices.get_mut(&hosting.device) else { return };
        move_at(ledger, now);
        let Some(quarters) = self.hosted.get_mut(&hosting) else { return };
        let size = match quarters.lodged() {
            Lodged::Out => return,
            Lodged::Loading { size, .. } => {
                ledger.withdraw(quarters.weights.bytes(size));
                size
            }
            Lodged::In { size } => {
                let bytes = quarters.weights.bytes(size);
                quarters.stay_end = quarters.stay_end.or(lost);
                ledger.give_back(bytes);
                ledger.free_soon(bytes);
                size
            }
            Lodged::Leaving { size } => {
                ledger.give_back(quarters.weights.bytes(size));
                size
            }
        };
        quarters.lodge(Lodged::Out);
        if let Some(stay_end) = quarters.stay_end.take() {
            end_stay(&mut quarters.weights, size, stay_end);
        }
    }

    pub fn carry(&mut self, directive: Directive, now: Moment) -> Carry {
        let hosting = directive.hosting();
        let still = self.scales.get(&hosting.device).zip(self.ledgers.devices.get(&hosting.device));
        let free = still.and_then(|(still, ledger)| still.free_since(moved_at(ledger)));
        let (stay_end, place) = (stay_ended(self, hosting), place_behind(self, hosting));
        let Some(quarters) = self.hosted.get_mut(&hosting) else { return Carry::Moot };
        let ledger = self.ledgers.devices.get_mut(&hosting.device);
        match (directive, quarters.lodged()) {
            (Directive::Load { size, .. }, Lodged::Out) => {
                if !ledger.is_some_and(|ledger| ledger.grant(quarters.weights.bytes(size))) {
                    return Carry::Unfunded;
                }
                quarters.lodge(Lodged::Loading { size, since: now, began: None, place });
                quarters.free_before = free;
                quarters.prepares = false;
                quarters.reading = StayRead::NotFitting;
                quarters.strait = None;
                Carry::Done
            }
            (Directive::Unload { .. }, Lodged::In { size }) => {
                let bytes = quarters.weights.bytes(size);
                quarters.lodge(Lodged::Leaving { size });
                quarters.stay_end = quarters.stay_end.or(stay_end);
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
