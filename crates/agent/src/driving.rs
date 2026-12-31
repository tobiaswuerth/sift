use sift_core::time::Moment;
use sift_plan::lodgings::Supply;
use sift_proto::worker::WorkerOrder;

use crate::folders::{Brought, PackageOpened};
use crate::machine::{AgentEffect, AgentEvent, Machine, Stale};
use crate::news::{WorkerEnd, WorkerLost};
use crate::watching::WorkerSampled;
use crate::{asks, directing, dispatch, folders, news, reading, telling, watching};

fn look(machine: &mut Machine, now: Moment, process: &AgentEvent, out: &mut Vec<AgentEffect>) {
    if let AgentEvent::Worked { worker, used } = *process {
        return watching::sample(machine, now, WorkerSampled { worker, used }, out);
    }
    let AgentEvent::ProcessEnded { worker } = process else { return };
    machine.planner.supply(now, Supply::Moved { device: worker.device });
}

fn follow(machine: &mut Machine, now: Moment, files: AgentEvent) {
    if let AgentEvent::Fetching { package, folder } = files {
        return folders::await_files(machine, package, folder);
    }
    if let AgentEvent::Arriving { package, arrived } = files {
        return machine.coming.arrive(package, arrived);
    }
    if let AgentEvent::Opened { model, package, pricer } = files {
        return folders::take_pricer(machine, now, PackageOpened { model, package, pricer });
    }
    let AgentEvent::Fetched { package, failed } = files else { return };
    folders::take_files(machine, now, Brought { package, failed });
}

fn hear(machine: &mut Machine, now: Moment, event: AgentEvent, out: &mut Vec<AgentEffect>) {
    match event {
        AgentEvent::Joined { engine } => asks::join(machine, engine, out),
        AgentEvent::Asked { engine, ask } => asks::ask(machine, now, engine, ask, out),
        AgentEvent::Left { engine } => asks::leave(machine, now, engine),
        AgentEvent::News { worker, news } => news::hear(machine, now, worker, news, out),
        AgentEvent::Ended { worker, why } => {
            news::end(machine, now, &WorkerLost { worker, how: WorkerEnd::Failed, why: &why }, out);
        }
        process @ (AgentEvent::ProcessEnded { .. } | AgentEvent::Worked { .. }) => look(machine, now, &process, out),
        AgentEvent::Read(sampled) => reading::read(machine, now, sampled, out),
        files @ (AgentEvent::Fetching { .. }
        | AgentEvent::Arriving { .. }
        | AgentEvent::Fetched { .. }
        | AgentEvent::Opened { .. }) => follow(machine, now, files),
        AgentEvent::Altered { folder, why } => machine.registry.altered.note(folder, why),
        AgentEvent::Tick => tick(machine, now, out),
    }
}

pub fn take(machine: &mut Machine, now: Moment, event: AgentEvent) -> Vec<AgentEffect> {
    let mut out = Vec::new();
    let ticked = matches!(event, AgentEvent::Tick);
    hear(machine, now, event, &mut out);
    folders::open(machine, &mut out);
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
    watching::watch(machine, now, out);
    telling::sign(machine, now, out);
    if machine.planner.lapse(now) || machine.owing() || telling::awaits_place(machine, now) {
        machine.mark(Stale::Soon);
    }
}
