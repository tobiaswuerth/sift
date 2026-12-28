use sift_core::time::Moment;
use sift_plan::hosting::{DeviceId, Hosting};
use sift_plan::lodgings::Supply;

use crate::asks::{price, settle_unable, supply};
use crate::known::DeviceRead;
use crate::machine::{AgentEffect, Machine, Stale};
use crate::news::end;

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
        end(machine, now, worker, DEVICE_GONE, out);
    }
    machine.hands.remove(&device);
    machine.reasons.retain(|at, _| at.device != device);
    machine.devices.remove(&device);
    machine.registry.forget(device);
    machine.planner.supply(now, Supply::Went { device });
    let models: Vec<_> = machine.registry.models().collect();
    for model in models {
        settle_unable(machine, now, model, out);
    }
    machine.mark(Stale::Now);
}

pub(crate) fn read(machine: &mut Machine, now: Moment, mut devices: Vec<DeviceRead>, out: &mut Vec<AgentEffect>) {
    devices.truncate(MOST_DEVICES_READ);
    let gone: Vec<DeviceId> =
        machine.devices.keys().filter(|known| !devices.iter().any(|read| read.id() == **known)).copied().collect();
    for device in gone {
        go(machine, now, device, out);
    }
    for device in &devices {
        let id = device.id();
        if !machine.devices.contains_key(&id) {
            come(machine, now, device);
        }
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
        machine.planner.supply(now, Supply::Read { device: id, free: device.free });
    }
}
