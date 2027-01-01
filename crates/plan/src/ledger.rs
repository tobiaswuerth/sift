use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use sift_core::time::Moment;

use crate::hosting::DeviceId;

pub const MOST_DEVICES: usize = 64;
pub const KEPT_FREE: u64 = 10;
pub const MOST_READINGS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Headroom {
    at: Moment,
    bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Headrooms {
    lowest: VecDeque<Headroom>,
}

impl Headrooms {
    fn note(&mut self, at: Moment, bytes: u64) {
        while self.lowest.pop_back_if(|last| last.bytes >= bytes).is_some() {}
        if self.lowest.len() >= MOST_READINGS {
            self.lowest.pop_back();
        }
        self.lowest.push_back(Headroom { at, bytes });
    }

    fn forget_since(&mut self, since: Moment) {
        while self.lowest.pop_back_if(|last| last.at > since).is_some() {}
    }

    fn held(&self, now: Moment, span: Duration) -> Option<u64> {
        let within = |room: &&Headroom| now.since(room.at) <= span;
        self.lowest.iter().find(within).or_else(|| self.lowest.back()).map(|room| room.bytes)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceLedger {
    total: u64,
    free: Option<u64>,
    ours: u64,
    promised: u64,
    landed: u64,
    freeing: u64,
    rooms: Headrooms,
    moved: Moment,
    overfull: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recount {
    pub known: u64,
    pub held: u64,
    pub since: Moment,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoomLacking {
    pub needs: u64,
    pub free: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormRoom {
    Enough,
    Short(RoomLacking),
    Barred(RoomLacking),
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DeviceRoom {
    pub(crate) free: u64,
    pub(crate) total: u64,
}

impl DeviceRoom {
    pub(crate) const fn tenth(self) -> u64 {
        self.total / KEPT_FREE
    }

    pub(crate) const fn budget(self) -> u64 {
        self.free.saturating_sub(self.tenth())
    }

    pub(crate) const fn without(self, held: u64) -> Self {
        Self { free: self.free.saturating_sub(held), total: self.total }
    }
}

pub fn recount(ledger: &mut DeviceLedger, recount: Recount) {
    ledger.ours = ledger.ours.saturating_sub(recount.known).saturating_add(recount.held);
    ledger.rooms.forget_since(recount.since);
}

pub(crate) fn resize(ledger: &mut DeviceLedger, total: u64) -> bool {
    let anew = ledger.total != total;
    if anew {
        ledger.total = total;
        ledger.rooms = Headrooms::default();
        ledger.overfull = None;
    }
    anew
}

pub(crate) fn room_within(ledger: &DeviceLedger, now: Moment, span: Duration) -> Option<DeviceRoom> {
    ledger.rooms.held(now, span).map(|free| DeviceRoom { free, total: ledger.total })
}

pub(crate) fn unread(ledger: &mut DeviceLedger) {
    ledger.free = None;
    ledger.rooms = Headrooms::default();
}

pub(crate) fn shows_nothing(ledger: &DeviceLedger) -> bool {
    ledger.free == Some(ledger.total)
}

pub(crate) fn note_overfull(ledger: &mut DeviceLedger, bytes: u64) {
    ledger.overfull = Some(ledger.overfull.map_or(bytes, |least| least.min(bytes)));
}

pub(crate) const fn forget_overfull(ledger: &mut DeviceLedger) {
    ledger.overfull = None;
}

pub(crate) const fn most_together(ledger: &DeviceLedger) -> u64 {
    match ledger.overfull {
        Some(bytes) => bytes.saturating_sub(1),
        None => u64::MAX,
    }
}

pub(crate) const fn missing_now(ledger: &DeviceLedger) -> u64 {
    match ledger.free {
        Some(free) => ledger.tenth().saturating_sub(free),
        None => 0,
    }
}

pub(crate) fn move_at(ledger: &mut DeviceLedger, now: Moment) {
    ledger.moved = ledger.moved.max(now);
}

pub(crate) const fn moved_at(ledger: &DeviceLedger) -> Moment {
    ledger.moved
}

pub(crate) fn outdated(ledger: &DeviceLedger, sampled: Moment) -> bool {
    sampled < ledger.moved
}

pub(crate) const fn admits(ledger: &DeviceLedger, bytes: u64, leaving: u64) -> bool {
    let Some(free) = ledger.free else { return false };
    let unread = ledger.promised.saturating_add(ledger.landed);
    let kept = bytes.saturating_add(ledger.tenth());
    let known = ledger.ours.saturating_add(ledger.promised).saturating_sub(leaving);
    let together = known == 0 || known.saturating_add(bytes) <= most_together(ledger);
    let free = free.saturating_add(leaving).saturating_sub(unread);
    together && free >= kept && ledger.total.saturating_sub(known) >= kept
}

#[must_use]
pub const fn taken(ledger: &DeviceLedger, free: u64) -> u64 {
    ledger.total.saturating_sub(free)
}

impl DeviceLedger {
    #[must_use]
    pub fn new(total: u64) -> Self {
        let (rooms, moved) = (Headrooms::default(), Moment::default());
        Self { total, free: None, ours: 0, promised: 0, landed: 0, freeing: 0, rooms, moved, overfull: None }
    }

    #[must_use]
    pub const fn tenth(&self) -> u64 {
        self.total / KEPT_FREE
    }

    pub fn read(&mut self, free: u64, at: Moment) {
        let free = free.min(self.total);
        self.free = Some(free);
        self.overfull.take_if(|_| free < self.total);
        self.freeing = 0;
        self.landed = 0;
        let held = self.ours.saturating_add(self.promised);
        self.rooms.note(at, free.saturating_add(held).min(self.total));
    }

    pub const fn free_soon(&mut self, bytes: u64) {
        self.freeing = self.freeing.saturating_add(bytes);
    }

    pub const fn grant(&mut self, bytes: u64) -> bool {
        let granted = admits(self, bytes, 0);
        if granted {
            self.promised = self.promised.saturating_add(bytes);
        }
        granted
    }

    pub const fn take(&mut self, bytes: u64) {
        self.promised = self.promised.saturating_sub(bytes);
        self.ours = self.ours.saturating_add(bytes);
        self.landed = self.landed.saturating_add(bytes);
    }

    pub const fn withdraw(&mut self, bytes: u64) {
        self.promised = self.promised.saturating_sub(bytes);
    }

    pub const fn give_back(&mut self, bytes: u64) {
        self.ours = self.ours.saturating_sub(bytes);
    }

    #[must_use]
    pub const fn short(&self) -> u64 {
        missing_now(self).saturating_sub(self.freeing)
    }

    #[must_use]
    pub fn budget(&self, now: Moment, span: Duration) -> u64 {
        room_within(self, now, span).map_or(0, DeviceRoom::budget).min(most_together(self))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ledgers {
    pub(crate) devices: BTreeMap<DeviceId, DeviceLedger>,
}

impl Ledgers {
    pub(crate) fn open(&mut self, device: DeviceId, total: u64) {
        if self.devices.len() < MOST_DEVICES {
            self.devices.insert(device, DeviceLedger::new(total));
        }
    }

    #[must_use]
    pub fn budgets(&self, now: Moment, horizon: Duration) -> BTreeMap<DeviceId, u64> {
        self.devices.iter().map(|(device, ledger)| (*device, ledger.budget(now, horizon))).collect()
    }

    #[must_use]
    pub fn short(&self) -> BTreeMap<DeviceId, u64> {
        self.devices.iter().map(|(device, ledger)| (*device, ledger.short())).collect()
    }
}
