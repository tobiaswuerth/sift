use sift_core::time::Moment;
use sift_plan::lodgings::Supply;
use sift_proto::worker::WorkerOrder;

use crate::folders::Brought;
use crate::machine::{AgentEffect, AgentEvent, Machine, Stale};
use crate::{asks, directing, dispatch, folders, news, reading, telling};

fn hear(machine: &mut Machine, now: Moment, event: AgentEvent, out: &mut Vec<AgentEffect>) {
    match event {
        AgentEvent::Joined { engine } => asks::join(machine, engine, out),
        AgentEvent::Asked { engine, ask } => asks::ask(machine, now, engine, ask, out),
        AgentEvent::Left { engine } => asks::leave(machine, now, engine),
        AgentEvent::News { worker, news } => news::hear(machine, now, worker, news, out),
        AgentEvent::Ended { worker, why } => news::end(machine, now, worker, &why, out),
        AgentEvent::ProcessEnded { worker } => machine.planner.supply(now, Supply::Moved { device: worker.device }),
        AgentEvent::Read(sampled) => reading::read(machine, now, sampled, out),
        AgentEvent::Fetching { package, folder } => folders::await_files(machine, package, folder),
        AgentEvent::Fetched { package, failed } => {
            folders::take_files(machine, now, Brought { package, failed });
        }
        AgentEvent::Tick => tick(machine, now, out),
    }
}

pub fn take(machine: &mut Machine, now: Moment, event: AgentEvent) -> Vec<AgentEffect> {
    let mut out = Vec::new();
    let ticked = matches!(event, AgentEvent::Tick);
    hear(machine, now, event, &mut out);
    asks::settle(machine, now, &mut out);
    machine.displaced &= !ticked;
    if machine.stale == Stale::Now || (ticked && machine.stale == Stale::Soon) {
        let told = out.len();
        directing::direct(machine, now, &mut out);
        machine.stale = Stale::Fresh;
        machine.displaced |= out.iter().skip(told).any(unloads);
    }
    dispatch::dispatch(machine, now, &mut out);
    out
}

const fn unloads(effect: &AgentEffect) -> bool {
    matches!(effect, AgentEffect::Order { order: WorkerOrder::Unload { .. }, .. })
}

fn tick(machine: &mut Machine, now: Moment, out: &mut Vec<AgentEffect>) {
    news::watch(machine, now, out);
    telling::sign(machine, now, out);
    if machine.planner.lapse(now) || machine.owing() || telling::awaits_room(machine, now) {
        machine.mark(Stale::Soon);
    }
}
