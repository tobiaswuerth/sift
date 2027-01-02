use sift_core::time::Moment;
use sift_plan::hosting::{DeviceId, DevicePlace, Hosting};
use sift_plan::lodgings::Supply;

use crate::folders::{price, supply};
use crate::known::{CardsRead, DeviceRead, DevicesRead, DevicesSampled, SampleTaken};
use crate::machine::{AgentEffect, Machine, Stale};
use crate::news::{WorkerEnd, WorkerLost, end};

pub const MOST_DEVICES_READ: usize = 64;
const DEVICE_GONE: &str = "the device left the machine";

fn come(machine: &mut Machine, now: Moment, device: &DeviceRead) {
    let id = device.id();
    machine.devices.insert(id, device.clone());
    let models: Vec<_> = machine.registry.models().collect();
    for model in &models {
        price(machine, now, Hosting { model: *model, device: id });
    }
    for model in models {
        supply(machine, now, Hosting { model, device: id });
    }
    machine.mark(Stale::Now);
}

fn go(machine: &mut Machine, now: Moment, device: DeviceId, out: &mut Vec<AgentEffect>) {
    let there: Vec<_> = machine.workers.keys().filter(|key| key.device == device).copied().collect();
    for worker in there {
        end(machine, now, &WorkerLost { worker, how: WorkerEnd::Aside, why: DEVICE_GONE }, out);
    }
    machine.hands.end(device, |_| true);
    machine.reasons.retain(|at, _| at.device != device);
    machine.devices.remove(&device);
    machine.registry.forget(device);
    machine.planner.supply(now, Supply::Went { device });
    machine.mark(Stale::Now);
}

fn sample(machine: &mut Machine, now: Moment, device: &DeviceRead, at: Moment) {
    let id = device.id();
    let tenth = device.total / sift_plan::ledger::KEPT_FREE;
    if device.free < tenth {
        for held in machine.calls.held().filter(|held| held.hosting.device == id) {
            held.sound = false;
        }
        machine.mark(Stale::Now);
    }
    let before = machine.devices.insert(id, device.clone());
    if before.is_some_and(|read| read.free != device.free) {
        machine.mark(Stale::Soon);
    }
    machine.planner.supply(now, Supply::Came { device: id, total: device.total });
    machine.planner.supply(at, Supply::Read { device: id, free: device.free });
}

const fn sampled(read: &DevicesRead, device: &DeviceRead) -> SampleTaken {
    match (device.place, &read.cards) {
        (DevicePlace::Processor, _) => read.processor,
        (DevicePlace::Card(_), CardsRead::Done) => SampleTaken::Fresh,
        (DevicePlace::Card(_), CardsRead::Awaited | CardsRead::Missed) => SampleTaken::Missed,
        (DevicePlace::Card(_), CardsRead::Unanswered { .. }) => SampleTaken::Unread,
    }
}

fn take_device(machine: &mut Machine, now: Moment, device: &DeviceRead, news: &DevicesSampled) {
    let id = device.id();
    if !machine.devices.contains_key(&id) {
        come(machine, now, device);
    }
    match (sampled(&news.read, device), device.place) {
        (SampleTaken::Missed, _) => {}
        (SampleTaken::Unread, DevicePlace::Card(_)) => {
            machine.planner.supply(now, Supply::Unread { device: id });
        }
        (SampleTaken::Fresh, _) | (SampleTaken::Unread, DevicePlace::Processor) => {
            sample(machine, now, device, news.at);
        }
    }
}

pub(crate) fn read(machine: &mut Machine, now: Moment, mut news: DevicesSampled, out: &mut Vec<AgentEffect>) {
    news.read.devices.truncate(MOST_DEVICES_READ);
    let same = |known: &DeviceRead, read: &DeviceRead| {
        read.id() == known.id() && read.name == known.name && read.driver == known.driver
    };
    let there = |known: &DeviceRead| news.read.devices.iter().any(|read| same(known, read));
    let gone: Vec<DeviceId> = machine.devices.values().filter(|known| !there(known)).map(DeviceRead::id).collect();
    for device in gone {
        go(machine, now, device, out);
    }
    for device in &news.read.devices {
        take_device(machine, now, device, &news);
    }
    if machine.cards != news.read.cards || machine.processor != news.read.processor {
        machine.mark(Stale::Now);
    }
    machine.cards = news.read.cards;
    machine.processor = news.read.processor;
}
