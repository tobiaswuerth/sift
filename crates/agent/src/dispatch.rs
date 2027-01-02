use sift_core::time::Moment;
use sift_plan::backlog::Backlog;
use sift_plan::hosting::{DeviceId, Hosting, ModelId};
use sift_plan::order::{InHand, Waits, next_call};
use sift_plan::planner::{Happening, strained};
use sift_proto::agent::AgentTold;
use sift_proto::calls::{CallHead, CallWork, ModelCall};
use sift_proto::worker::WorkerOrder;

use crate::asks::rebacklog;
use crate::calls::{HeldAt, InHandCall, PicturesAhead, QueuedCall, pictures_ahead};
use crate::hands::{Hand, HandAsked, HandOn};
use crate::known::{WorkerKey, takes_turns};
use crate::machine::{AgentEffect, HostedAt, Machine, Stands, WorkerSeat};

struct ReadyModel {
    worker: WorkerKey,
    model: ModelId,
    turns: bool,
    each: f64,
    search: bool,
    asked: HandAsked,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SearchesHere {
    Apart,
    SomeWait,
}

struct WorkerThere<'a> {
    worker: WorkerKey,
    seat: &'a WorkerSeat,
    aside: bool,
}

fn on_device(machine: &Machine, device: DeviceId) -> impl Iterator<Item = WorkerThere<'_>> {
    let there = machine.workers.iter().filter(move |(worker, _)| worker.device == device);
    there.map(|(worker, seat)| WorkerThere { worker: *worker, seat, aside: machine.hands.stands_aside(*worker) })
}

fn asked_of(hosted: &HostedAt, call: &QueuedCall, beside: SearchesHere) -> HandAsked {
    match (hosted.searched_apart() && call.lost == 0, call.search, beside) {
        (true, true, _) => HandAsked::Apart,
        (true, false, SearchesHere::Apart) => HandAsked::Ahead,
        (true, false, SearchesHere::SomeWait) => HandAsked::Single,
        (false, ..) => HandAsked::Alone,
    }
}

fn searches_here(machine: &Machine, device: DeviceId) -> SearchesHere {
    let searched =
        |model: &ModelId| machine.registry.model(*model).is_some_and(|known| !takes_turns(known.package.kind));
    let waits = |(model, hosted): (&ModelId, &HostedAt)| {
        searched(model) && !hosted.searched_apart() && matches!(hosted.stands, Stands::In | Stands::Loading { .. })
    };
    let some = on_device(machine, device).any(|there| there.seat.hosted.iter().any(waits));
    if some { SearchesHere::SomeWait } else { SearchesHere::Apart }
}

fn ready(machine: &Machine, device: DeviceId) -> Vec<ReadyModel> {
    let (draining, beside) = (machine.planner.draining(), searches_here(machine, device));
    let mut found = Vec::new();
    for WorkerThere { worker, seat, aside } in on_device(machine, device) {
        for (model, hosted) in seat.hosted.iter().filter(|(_, hosted)| hosted.stands == Stands::In) {
            let (model, each) = (*model, hosted.each);
            let turns = machine.registry.model(model).is_some_and(|known| takes_turns(known.package.kind));
            let one = |search, asked| ReadyModel { worker, model, turns, each, search, asked };
            let call = machine.calls.waiting(model).next().filter(|_| !draining.contains(&Hosting { model, device }));
            let due = match call {
                _ if turns => hosted.waits.then(|| one(false, HandAsked::Alone)),
                call => call.map(|call| one(call.search, asked_of(hosted, call, beside))),
            };
            found.extend(due.filter(|ready| !aside || ready.asked == HandAsked::Apart));
        }
    }
    found
}

fn soonest(machine: &Machine, model: ModelId) -> Option<CallSending> {
    let call = machine.calls.waiting(model).next()?;
    let draining = machine.planner.draining();
    let offer = |(worker, seat): (&WorkerKey, &WorkerSeat)| {
        let at = Hosting { model, device: worker.device };
        let hosted = seat.hosted.get(&model).filter(|hosted| hosted.stands == Stands::In)?;
        let ahead = pictures_ahead(&machine.calls, at);
        let takes = !draining.contains(&at) && ahead.admits(call, hosted.window());
        let ends = f64::from(ahead.calls.saturating_add(1)) * hosted.each;
        takes.then_some(PlaceOffered {
            sending: CallSending { worker: *worker, at, place: HeldAt::Pool, asked: HandAsked::Alone },
            ends,
            ahead,
        })
    };
    let sooner = |one: &PlaceOffered, other: &PlaceOffered| {
        one.ends.total_cmp(&other.ends).then(one.ahead.calls.cmp(&other.ahead.calls))
    };
    machine.workers.iter().filter_map(offer).min_by(sooner).map(|offered| offered.sending)
}

fn hand_ahead(machine: &mut Machine, now: Moment, out: &mut Vec<AgentEffect>) {
    let turns = |model: &ModelId| machine.registry.model(*model).is_some_and(|known| takes_turns(known.package.kind));
    let models: Vec<ModelId> = machine.registry.models().filter(turns).collect();
    for model in models {
        while let Some(sending) = soonest(machine, model) {
            let Some(call) = machine.calls.pop(model) else { break };
            if !send(machine, now, &sending, call, out) {
                break;
            }
        }
    }
}

struct PlaceOffered {
    sending: CallSending,
    ends: f64,
    ahead: PicturesAhead,
}

struct CallSending {
    worker: WorkerKey,
    at: Hosting,
    place: HeldAt,
    asked: HandAsked,
}

fn begin(machine: &mut Machine, now: Moment, sending: &CallSending, agent: u64) {
    let CallSending { worker, at, place, asked } = *sending;
    machine.planner.hear(now, Happening::Began { hosting: at });
    if place == HeldAt::Pool {
        return;
    }
    machine.hands.take(HandOn::new(worker, Hand::Call { agent, model: at.model }, asked, now));
    machine.workers.entry(worker).and_modify(|seat| seat.heard = now);
}

fn send(
    machine: &mut Machine,
    now: Moment,
    sending: &CallSending,
    call: QueuedCall,
    out: &mut Vec<AgentEffect>,
) -> bool {
    let CallSending { worker, at, place, .. } = *sending;
    let rowed = matches!(call.work, CallWork::Encode { .. } | CallWork::Rank { .. });
    let most = machine.hosted(at).and_then(|hosted| hosted.facts.as_ref()).map_or(u32::MAX, |facts| facts.most_rows);
    if rowed && call.work.pieces() > most {
        out.push(AgentEffect::Tell { engine: call.engine, told: AgentTold::Crowded { call: call.id } });
        rebacklog(machine, now, at.model);
        return true;
    }
    let (search, mut work) = (call.search, call.work.clone());
    if let CallWork::Outline { lines, .. } = &mut work {
        *lines = machine.registry.model(at.model).and_then(|known| known.beside).map(|beside| beside.0);
    }
    let sound = !strained(&machine.planner, at.device);
    let handed = InHandCall { call, hosting: at, place, sound, withdrawn: false };
    let agent = match machine.calls.hand(handed) {
        Ok(agent) => agent,
        Err(unhanded) => {
            machine.calls.requeue(at.model, unhanded.call);
            return false;
        }
    };
    begin(machine, now, sending, agent);
    let head = CallHead { id: agent, model: at.model.0, search };
    out.push(AgentEffect::Order { worker, order: WorkerOrder::Call(ModelCall { head, work }) });
    rebacklog(machine, now, at.model);
    true
}

fn sought(machine: &Machine, device: DeviceId) -> bool {
    let asked = |model: ModelId| machine.calls.waiting(model).any(|call| call.search);
    on_device(machine, device).any(|WorkerThere { seat, aside, .. }| {
        !aside && seat.hosted.iter().any(|(model, hosted)| hosted.stands != Stands::Leaving && asked(*model))
    })
}

fn waits(machine: &Machine, ready: &[ReadyModel], now: Moment) -> Vec<Waits> {
    let none = Backlog { units: 0, searches: 0, worth: 0.0, head: 0.0, since: now };
    let backlogs = machine.planner.situation(now).backlogs;
    let waiting = |one: &ReadyModel| Waits {
        model: one.model,
        search: one.search,
        each: one.each,
        backlog: backlogs.get(&one.model).copied().unwrap_or(none),
    };
    ready.iter().map(waiting).collect()
}

fn next(machine: &Machine, now: Moment, device: DeviceId) -> Option<ReadyModel> {
    let mut ready = ready(machine, device);
    let admitted = |one: &ReadyModel| machine.hands.admits(one.worker, one.asked);
    if sought(machine, device) {
        ready.retain(|one| one.search && admitted(one));
    }
    if !ready.iter().any(admitted) {
        return None;
    }
    let place = next_call(&waits(machine, &ready, now), InHand { searches: 0, bulk: 0 }, now)?;
    Some(ready.swap_remove(place)).filter(admitted)
}

fn run(machine: &mut Machine, now: Moment, device: DeviceId, out: &mut Vec<AgentEffect>) -> bool {
    let Some(ReadyModel { worker, model, turns, asked, .. }) = next(machine, now, device) else { return false };
    let at = Hosting { model, device };
    if turns {
        machine.hosted(at).into_iter().for_each(|hosted| hosted.waits = false);
        machine.hands.take(HandOn::new(worker, Hand::Turn { model }, asked, now));
        machine.planner.hear(now, Happening::Began { hosting: at });
        machine.workers.entry(worker).and_modify(|seat| seat.heard = now);
        out.push(AgentEffect::Order { worker, order: WorkerOrder::Turn { model: model.0 } });
        return true;
    }
    let sending = CallSending { worker, at, place: HeldAt::Device, asked };
    machine.calls.pop(model).is_some_and(|call| send(machine, now, &sending, call, out))
}

pub(crate) fn dispatch(machine: &mut Machine, now: Moment, out: &mut Vec<AgentEffect>) {
    let devices: Vec<DeviceId> = machine.devices.keys().copied().collect();
    hand_ahead(machine, now, out);
    for device in devices {
        while run(machine, now, device, out) {}
    }
}
