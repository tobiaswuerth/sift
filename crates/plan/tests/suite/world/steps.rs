use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::hosting::{DeviceId, Hosting};
use sift_plan::hung::{LoadNews, WORKER_SILENT};
use sift_plan::lodgings::Supply;
use sift_plan::order::{InHand, Waits, next_call};
use sift_plan::planner::{Happening, Reasoned};
use sift_plan::reckoning::Directive;

use super::queue::Call;
use super::{Event, Truth, UNREAD, World, busy_on, cut_off, delay};

pub(crate) fn free(world: &World, device: DeviceId) -> u64 {
    let ours = holding(world, device);
    let others = world.others.get(&device).copied().unwrap_or(0);
    world.totals.get(&device).copied().unwrap_or(0).saturating_sub(ours).saturating_sub(others)
}

pub(crate) fn holding(world: &World, device: DeviceId) -> u64 {
    world.held.iter().filter(|(hosting, _)| hosting.device == device).map(|(_, bytes)| *bytes).sum()
}

pub(crate) fn truth(world: &World, hosting: Hosting, size: u32) -> Option<Truth> {
    world.truths.get(&hosting)?.iter().find(|truth| truth.size == size).copied()
}

pub(super) fn finish(world: &mut World) {
    let loaded: Vec<Hosting> =
        world.loading.iter().filter(|(_, load)| load.0 <= world.now).map(|(hosting, _)| *hosting).collect();
    for hosting in loaded {
        let Some((_, size)) = world.loading.remove(&hosting) else { continue };
        if world.hangs.contains(&hosting) {
            fail(world, hosting);
            continue;
        }
        world.ready.insert(hosting, size);
        world.planner.hear(world.now, Happening::Loaded { hosting });
    }
    let turned: Vec<Hosting> =
        world.turns.iter().filter(|(_, at)| **at <= world.now).map(|(hosting, _)| *hosting).collect();
    for hosting in turned {
        world.turns.remove(&hosting);
        world.planner.hear(world.now, Happening::Load { hosting, news: LoadNews::Began });
    }
    let left: Vec<Hosting> =
        world.leaving.iter().filter(|(_, at)| **at <= world.now).map(|(hosting, _)| *hosting).collect();
    for hosting in left {
        world.leaving.remove(&hosting);
        world.held.remove(&hosting);
        world.planner.hear(world.now, Happening::Unloaded { hosting });
    }
    let ended: Vec<DeviceId> =
        world.running.iter().filter(|(_, call)| call.told <= world.now).map(|(device, _)| *device).collect();
    for device in ended {
        let Some(call) = world.running.remove(&device) else { continue };
        land(world, &call);
    }
}

fn land(world: &mut World, call: &Call) {
    let took = call.ends.since(call.began);
    world.planner.hear(world.now, Happening::Ran { hosting: call.hosting, units: call.units, took: Some(took) });
    if call.search {
        let asked = world.asked.entry(call.hosting.model).or_default();
        if !asked.is_empty() {
            world.told.searched.push(world.now.since(asked.remove(0)));
        }
    } else {
        let done = world.told.done.entry(call.hosting.model).or_default();
        *done = done.saturating_add(call.units);
    }
}

pub(super) fn report(world: &mut World) {
    for device in world.totals.clone().into_keys() {
        let free = if world.unread.contains(&device) { UNREAD } else { free(world, device) };
        world.planner.supply(world.now, Supply::Read { device, free });
    }
    let search = world.pace.search;
    let busy = world.queues.values().any(|queue| queue.units() > 0 || queue.searches > 0) || !world.running.is_empty();
    world.planner.hear(world.now, Happening::Works { busy });
    for (model, queue) in &world.queues {
        let backlog = queue.backlog(world.now, search);
        world.planner.hear(world.now, Happening::Waits { model: *model, backlog });
    }
}

pub(super) fn obey(world: &mut World, told: Reasoned) {
    match told.directive {
        Directive::Load { hosting, size } => load(world, hosting, size),
        Directive::Unload { hosting } => unload(world, hosting, told),
    }
}

fn of_one_worker(world: &World, one: Hosting, other: Hosting) -> bool {
    let group = |hosting: Hosting| world.prices.get(&hosting).map(|prices| prices.group);
    one.device == other.device && group(one) == group(other)
}

fn load(world: &mut World, hosting: Hosting, size: u32) {
    let Some(truth) = truth(world, hosting, size) else { return };
    let tenth = world.totals.get(&hosting.device).copied().unwrap_or(0) / 10;
    let room = free(world, hosting.device);
    if room < truth.bytes {
        return refuse(world, hosting, size);
    }
    if room < truth.bytes.saturating_add(tenth) && !world.unread.contains(&hosting.device) {
        world.told.faults.push(format!("{:?}: a load of {hosting:?} leaves less than a tenth free", world.now));
    }
    let ahead = |(other, _): &(&Hosting, &(Moment, u32))| of_one_worker(world, **other, hosting);
    let turn = world.loading.iter().filter(ahead).map(|(_, load)| load.0).max().unwrap_or(world.now);
    if turn > world.now {
        world.turns.insert(hosting, turn);
    } else {
        world.planner.hear(world.now, Happening::Load { hosting, news: LoadNews::Began });
    }
    world.held.insert(hosting, truth.bytes);
    let takes = if world.hangs.contains(&hosting) { WORKER_SILENT } else { truth.load };
    let ends = turn.max(world.now).after(takes).after(delay(world));
    world.loading.insert(hosting, (ends, size));
    world.told.loads.push(hosting);
    world.told.events.push((world.now, Event::Load(hosting, size)));
}

fn refuse(world: &mut World, hosting: Hosting, size: u32) {
    world.told.events.push((world.now, Event::Refused(hosting, size)));
    world.stirred |= world.queues.get(&hosting.model).is_some_and(|queue| queue.searches > 0);
    world.planner.hear(world.now, Happening::Unloaded { hosting });
    if holding(world, hosting.device) > 0 {
        return world.planner.supply(world.now, Supply::Crowded { hosting, size });
    }
    let Some(prices) = world.prices.get_mut(&hosting) else { return };
    prices.sizes.retain(|price| price.size != size);
    let prices = prices.clone();
    let supply =
        if prices.sizes.is_empty() { Supply::Unpriced { hosting } } else { Supply::Priced { hosting, prices } };
    world.planner.supply(world.now, supply);
}

fn fail(world: &mut World, hosting: Hosting) {
    let ended: Vec<Hosting> =
        world.held.keys().filter(|other| of_one_worker(world, **other, hosting)).copied().collect();
    if busy_on(world, hosting.device).is_some_and(|busy| ended.contains(&busy)) {
        cut_off(world, hosting.device);
    }
    for one in ended {
        world.loading.remove(&one);
        world.turns.remove(&one);
        world.ready.remove(&one);
        world.leaving.remove(&one);
        world.held.remove(&one);
        world.planner.hear(world.now, Happening::Unloaded { hosting: one });
    }
    world.told.failed.push((world.now, hosting));
    world.planner.hear(world.now, Happening::Load { hosting, news: LoadNews::Failed });
}

fn unload(world: &mut World, hosting: Hosting, told: Reasoned) {
    if world.running.values().any(|call| call.hosting == hosting) {
        world.told.faults.push(format!("{:?}: {hosting:?} is put out while it runs a call", world.now));
    }
    world.ready.remove(&hosting);
    world.loading.remove(&hosting);
    world.told.unloads.push((hosting, told.reason));
    world.told.events.push((world.now, Event::Unload(hosting, told.reason)));
    let wait = delay(world);
    if wait.is_zero() {
        world.held.remove(&hosting);
        world.stirred = true;
        world.planner.hear(world.now, Happening::Unloaded { hosting });
    } else {
        world.leaving.insert(hosting, world.now.after(wait));
    }
}

fn sought_there(world: &World, device: DeviceId) -> bool {
    world.loading.keys().chain(world.ready.keys()).any(|hosting| {
        hosting.device == device && world.queues.get(&hosting.model).is_some_and(|queue| queue.searches > 0)
    })
}

fn waits(world: &World, device: DeviceId) -> Vec<Waits> {
    let sought = sought_there(world, device);
    let mut waits = Vec::new();
    let draining = world.planner.draining();
    let ready = world.ready.iter().filter(|(hosting, _)| hosting.device == device && !draining.contains(hosting));
    for (hosting, size) in ready {
        let (Some(queue), Some(truth)) = (world.queues.get(&hosting.model), truth(world, *hosting, *size)) else {
            continue;
        };
        let backlog = queue.backlog(world.now, world.pace.search);
        let each = truth.a_second.recip();
        if queue.searches > 0 {
            waits.push(Waits { model: hosting.model, search: true, each, backlog });
        } else if backlog.units > 0 && !sought {
            waits.push(Waits { model: hosting.model, search: false, each, backlog });
        }
    }
    waits
}

fn held_back(world: &World, device: DeviceId) -> bool {
    world.loading.keys().any(|hosting| {
        hosting.device == device && world.queues.get(&hosting.model).is_some_and(|queue| queue.searches > 0)
    })
}

pub(super) fn begin(world: &mut World) {
    for device in world.totals.clone().into_keys() {
        if world.running.contains_key(&device) {
            continue;
        }
        let waits = waits(world, device);
        let in_hand = InHand { searches: 0, bulk: 0 };
        let Some(chosen) = next_call(&waits, in_hand, world.now).and_then(|place| waits.get(place)) else {
            if !waits.is_empty() {
                world.told.faults.push(format!("{:?}: {device:?} idles while work waits", world.now));
            }
            continue;
        };
        if !chosen.search && waits.iter().any(|call| call.search) {
            world.told.faults.push(format!("{:?}: a bulk call starts on {device:?} while a search waits", world.now));
        }
        if !chosen.search && held_back(world, device) {
            world
                .told
                .delayed
                .push(format!("{:?}: {device:?} starts a bulk call as a search's model loads", world.now));
        }
        start(world, device, chosen);
    }
}

fn start(world: &mut World, device: DeviceId, chosen: &Waits) {
    let hosting = Hosting { model: chosen.model, device };
    let rows = u64::from(world.ready.get(&hosting).copied().unwrap_or(0));
    let most = world.pace.rows.get(&chosen.model).map_or(world.pace.call, |row| row.saturating_mul(rows));
    let search = world.pace.search;
    let queue = world.queues.entry(chosen.model).or_default();
    let units = if chosen.search { search } else { queue.units().min(most) };
    if chosen.search {
        queue.searches = queue.searches.saturating_sub(1);
    } else {
        queue.take(units);
    }
    let took = Duration::from_secs_f64(Duration::from_secs(units).as_secs_f64() * chosen.each);
    let ends = world.now.after(took);
    let told = ends.after(delay(world));
    let call = Call { hosting, units, search: chosen.search, began: world.now, ends, told };
    world.told.calls.push((hosting, chosen.search));
    world.told.events.push((world.now, Event::Began(hosting, chosen.search)));
    world.planner.hear(world.now, Happening::Began { hosting });
    world.running.insert(device, call);
}
