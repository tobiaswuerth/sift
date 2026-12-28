use std::collections::VecDeque;
use std::time::Duration;

use sift_core::time::Moment;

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
    free: u64,
    ours: u64,
    promised: u64,
    landed: u64,
    freeing: u64,
    rooms: Headrooms,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recount {
    pub known: u64,
    pub held: u64,
    pub since: Moment,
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
    }
    anew
}

#[must_use]
pub const fn taken(ledger: &DeviceLedger, free: u64) -> u64 {
    ledger.total.saturating_sub(free)
}

impl DeviceLedger {
    #[must_use]
    pub fn new(total: u64) -> Self {
        Self { total, free: 0, ours: 0, promised: 0, landed: 0, freeing: 0, rooms: Headrooms::default() }
    }

    #[must_use]
    pub const fn tenth(&self) -> u64 {
        self.total / KEPT_FREE
    }

    pub fn read(&mut self, free: u64, at: Moment) {
        self.free = free.min(self.total);
        self.freeing = 0;
        self.landed = 0;
        let held = self.ours.saturating_add(self.promised);
        self.rooms.note(at, self.free.saturating_add(held).min(self.total));
    }

    pub const fn free_soon(&mut self, bytes: u64) {
        self.freeing = self.freeing.saturating_add(bytes);
    }

    pub const fn grant(&mut self, bytes: u64) -> bool {
        let unread = self.promised.saturating_add(self.landed);
        let kept = bytes.saturating_add(self.tenth());
        let known = self.ours.saturating_add(self.promised);
        let granted = self.free.saturating_sub(unread) >= kept && self.total.saturating_sub(known) >= kept;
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
        self.tenth().saturating_sub(self.free.saturating_add(self.freeing))
    }

    #[must_use]
    pub fn budget(&self, now: Moment, span: Duration) -> u64 {
        self.rooms.held(now, span).map_or(0, |bytes| bytes.saturating_sub(self.tenth()))
    }
}
