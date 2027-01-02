use sift_core::time::Moment;
use sift_plan::backlog::Backlog;
use sift_plan::hosting::{Hosting, ModelId};
use sift_plan::planner::{Happening, Reason};
use sift_proto::agent::AgentTold;
use sift_proto::asks::{EngineAsk, PackageAt, WorkWaits};
use sift_proto::calls::ModelCall;
use sift_proto::worker::VERSION;

use crate::able::{Verdict, coming, judge_unserved, unable, why};
use crate::calls::{QueuedCall, pop_search};
use crate::folders::place;
use crate::known::{takes_turns, tell};
use crate::machine::{AgentEffect, EngineSeat, MOST_ENGINES, Machine, Stale, UserOf};
use crate::preparing::awaited_preparing;
use crate::telling::{devices_told, facts_told, state};

const FULL: &str = "the agent serves as many engines as it can: end one of them first";
const UNUSED: &str = "the engine did not say which package that model is: use the same sift on both ends";
const TOO_MANY_MODELS: &str = "the agent knows as many models as it can hold: end it on its machine with `sift agent --end`; sift's own \
     agent is started anew by the next call, one that listens is started there by hand";
const UNPRICED: &str = "the model cannot be loaded on any device of this agent";
const FETCHING: &str =
    "the model's files are being fetched to the agent's machine: its meaning joins the search once they are there";
const BY_WORDS_TILL_THEN: &str = "until then the search goes by its words alone";
const FIRST_WORTH: f64 = 1.0;

pub(crate) fn join(machine: &mut Machine, engine: u32, out: &mut Vec<AgentEffect>) {
    if machine.engines.len() >= MOST_ENGINES {
        out.push(AgentEffect::Tell { engine, told: AgentTold::NotNow { call: 0, reason: FULL.to_owned() } });
        out.push(AgentEffect::Part { engine });
        return;
    }
    machine.engines.insert(engine, EngineSeat::default());
    let told = AgentTold::Joined { version: VERSION, devices: devices_told(machine) };
    out.push(AgentEffect::Tell { engine, told });
}

pub(crate) fn rebacklog(machine: &mut Machine, now: Moment, model: ModelId) {
    if machine.registry.model(model).is_none() {
        return;
    }
    let told: Vec<Backlog> = machine.engines.values().filter_map(|seat| seat.owed.get(&model).copied()).collect();
    let head = told
        .iter()
        .map(|owed| owed.head)
        .fold(None, |best: Option<f64>, head| Some(best.map_or(head, |held| held.max(head))));
    let head = head.filter(|head| *head > 0.0).unwrap_or(FIRST_WORTH);
    let queued = machine.calls.waiting(model).map(|call| call.units).fold(0, u64::saturating_add);
    let sought = machine.calls.waiting(model).filter(|call| call.search);
    let searches = sought.map(|call| call.units).fold(0, u64::saturating_add);
    let waiting = machine.calls.waiting(model).map(|call| call.since).min();
    let since = told.iter().map(|owed| owed.since).chain(waiting).min().unwrap_or(now);
    let units = told.iter().map(|owed| owed.units).fold(queued, u64::saturating_add);
    let worth = sift_core::num::real(queued).mul_add(head, told.iter().map(|owed| owed.worth).sum::<f64>());
    machine.planner.hear(now, Happening::Waits { model, backlog: Backlog { units, searches, worth, head, since } });
}

fn keep(machine: &mut Machine, now: Moment, model: ModelId) {
    let stay = machine.gaps.entry(model).or_default().stay();
    machine.planner.hear(now, Happening::Sought { model, stay });
    machine.mark(Stale::Now);
}

fn seek(machine: &mut Machine, now: Moment, model: ModelId) {
    if unable(machine, model, now).is_some() {
        return;
    }
    machine.gaps.entry(model).or_default().mark(now);
    keep(machine, now, model);
}

fn fail_calls(machine: &mut Machine, now: Moment, model: ModelId, reason: &str, out: &mut Vec<AgentEffect>) {
    if machine.calls.waiting(model).next().is_none() {
        return;
    }
    while let Some(call) = machine.calls.pop(model) {
        let number = machine.engines.get(&call.engine).and_then(|seat| seat.number(model)).unwrap_or(0);
        let told = AgentTold::Unable { call: call.id, model: number, reason: reason.to_owned() };
        out.push(AgentEffect::Tell { engine: call.engine, told });
    }
    rebacklog(machine, now, model);
}

fn put_off_searches(machine: &mut Machine, now: Moment, model: ModelId, why: &str, out: &mut Vec<AgentEffect>) {
    let mut any = false;
    while let Some(call) = pop_search(&mut machine.calls, model) {
        let told = AgentTold::NotNow { call: call.id, reason: format!("{why}; {BY_WORDS_TILL_THEN}") };
        out.push(AgentEffect::Tell { engine: call.engine, told });
        any = true;
    }
    if any {
        rebacklog(machine, now, model);
    }
}

fn tell_users(machine: &Machine, model: ModelId, reason: &str, out: &mut Vec<AgentEffect>) {
    let tell = |user: UserOf| {
        let told = AgentTold::Unable { call: 0, model: user.number, reason: reason.to_owned() };
        AgentEffect::Tell { engine: user.engine, told }
    };
    out.extend(machine.users(model).into_iter().map(tell));
}

pub(crate) fn settle(machine: &mut Machine, now: Moment, out: &mut Vec<AgentEffect>) {
    let models: Vec<ModelId> = machine.registry.models().collect();
    for model in models {
        if let Some(said) = awaited_preparing(machine, model) {
            put_off_searches(machine, now, model, &said, out);
        }
        let judged = judge_unserved(machine, model, now);
        let verdict = judged.as_ref().map_or(Verdict::Open, |judged| judged.verdict);
        let said =
            judged.filter(|_| matches!(verdict, Verdict::NotNow | Verdict::Unable)).map_or_default(|one| why(&one));
        if verdict == Verdict::NotNow {
            put_off_searches(machine, now, model, &said, out);
        }
        let reason = (verdict == Verdict::Unable).then(|| format!("{UNPRICED}: {said}"));
        if let Some(reason) = &reason {
            machine.planner.hear(now, Happening::Unsought { model });
            fail_calls(machine, now, model, reason, out);
            let told = machine.registry.model(model).and_then(|known| known.told.as_ref());
            if told != Some(reason) {
                tell_users(machine, model, reason, out);
            }
        }
        tell(&mut machine.registry, model, reason);
    }
}

struct ModelUsing<'a> {
    engine: u32,
    number: u32,
    package: &'a PackageAt,
    beside: Option<&'a PackageAt>,
}

fn register(machine: &mut Machine, now: Moment, using: &ModelUsing<'_>, out: &mut Vec<AgentEffect>) {
    let ModelUsing { engine, number, package, beside } = *using;
    let taken = machine.engines.get(&engine).is_some_and(|seat| seat.takes(number));
    let Some(model) = taken.then(|| machine.registry.know(package, beside)).flatten() else {
        out.push(AgentEffect::Tell {
            engine,
            told: AgentTold::Refused { call: 0, reason: TOO_MANY_MODELS.to_owned() },
        });
        return;
    };
    let companion = machine.registry.model(model).and_then(|known| known.beside);
    if let Some((lines, at)) = companion.zip(beside) {
        place(machine, now, lines, at);
    }
    place(machine, now, model, package);
    let before = machine.engines.get_mut(&engine).and_then(|seat| {
        let before = seat.uses.insert(number, model).filter(|before| *before != model)?;
        seat.number(before).is_none().then(|| seat.owed.remove(&before)).map(|_| before)
    });
    if let Some(before) = before {
        rebacklog(machine, now, before);
    }
    rebacklog(machine, now, model);
    tell(&mut machine.registry, model, None);
    out.extend(
        facts_told(machine, model)
            .into_iter()
            .filter(|told| matches!(told, AgentEffect::Tell { engine: to, .. } if *to == engine)),
    );
    machine.mark(Stale::Now);
}

fn owes(machine: &mut Machine, now: Moment, engine: u32, waits: &WorkWaits) {
    let Some(seat) = machine.engines.get_mut(&engine) else { return };
    let Some(model) = seat.uses.get(&waits.model).copied() else { return };
    let since = Moment::at(now.nanos().saturating_sub(waits.waited_ms.saturating_mul(1_000_000)));
    if waits.units == 0 {
        seat.owed.remove(&model);
    } else {
        let owed = Backlog { units: waits.units, searches: 0, worth: waits.worth, head: waits.head, since };
        seat.owed.insert(model, owed);
    }
    rebacklog(machine, now, model);
    if waits.units > 0 {
        machine.await_work(model);
    } else {
        machine.mark(Stale::Soon);
    }
}

fn withdraw(machine: &mut Machine, now: Moment, engine: u32, id: Option<u64>) {
    for model in machine.calls.withdraw(engine, id) {
        rebacklog(machine, now, model);
    }
    machine.mark(Stale::Soon);
}

fn call(machine: &mut Machine, now: Moment, engine: u32, call: ModelCall, out: &mut Vec<AgentEffect>) {
    let ModelCall { head, work } = call;
    let refuse = |reason: &str| AgentEffect::Tell {
        engine,
        told: AgentTold::Refused { call: head.id, reason: reason.to_owned() },
    };
    let used = machine.engines.get(&engine).and_then(|seat| seat.uses.get(&head.model)).copied();
    let Some(model) = used else { return out.push(refuse(UNUSED)) };
    let search = head.search && machine.registry.model(model).is_some_and(|known| !takes_turns(known.package.kind));
    let queued = QueuedCall { engine, id: head.id, search, units: work.units(), work, since: now, lost: 0 };
    if search && coming(machine, model) {
        let told = AgentTold::NotNow { call: head.id, reason: FETCHING.to_owned() };
        return out.push(AgentEffect::Tell { engine, told });
    }
    if let Some(why) = unable(machine, model, now) {
        let told = AgentTold::Unable { call: head.id, model: head.model, reason: format!("{UNPRICED}: {why}") };
        return out.push(AgentEffect::Tell { engine, told });
    }
    if machine.calls.queue(model, queued).is_err() {
        return out.push(AgentEffect::Tell { engine, told: AgentTold::Crowded { call: head.id } });
    }
    if search {
        keep(machine, now, model);
    }
    rebacklog(machine, now, model);
    machine.await_work(model);
}

fn rework(machine: &mut Machine, now: Moment) {
    let any = machine.engines.values().any(|seat| seat.busy);
    machine.planner.hear(now, Happening::Works { busy: any });
    machine.mark(Stale::Soon);
}

fn seek_all(machine: &mut Machine, now: Moment, engine: u32, numbers: &[u32]) {
    let uses = machine.engines.get(&engine).map_or_default(|seat| seat.uses.clone());
    for model in numbers.iter().filter_map(|number| uses.get(number)) {
        seek(machine, now, *model);
        machine.engines.entry(engine).and_modify(|seat| seat.sought.extend([*model]));
    }
}

fn renew(machine: &mut Machine, now: Moment, engine: u32, number: u32, out: &mut Vec<AgentEffect>) {
    let Some(model) = machine.engines.get(&engine).and_then(|seat| seat.uses.get(&number)).copied() else { return };
    let devices: Vec<_> = machine.devices.keys().copied().collect();
    for at in devices.into_iter().map(|device| Hosting { model, device }) {
        let served = machine.hosted(at).is_some_and(|hosted| hosted.served.contains(&engine));
        if served && machine.planner.release(at, now) {
            machine.reasons.insert(at, Reason::Unsound);
            machine.unload(at, out);
        }
    }
    machine.mark(Stale::Soon);
}

fn attend(machine: &mut Machine, now: Moment, engine: u32, ask: &EngineAsk, out: &mut Vec<AgentEffect>) {
    match ask {
        EngineAsk::Works { busy } => {
            machine.engines.entry(engine).and_modify(|seat| seat.busy = *busy);
            rework(machine, now);
        }
        EngineAsk::Status => out.push(AgentEffect::Tell { engine, told: AgentTold::State(state(machine, now)) }),
        EngineAsk::Bye => {
            leave(machine, now, engine);
            out.push(AgentEffect::Part { engine });
        }
        EngineAsk::End | EngineAsk::Close { .. } => out.push(AgentEffect::Close),
        EngineAsk::Join { .. }
        | EngineAsk::Uses { .. }
        | EngineAsk::Waits(_)
        | EngineAsk::Sought { .. }
        | EngineAsk::Call(_)
        | EngineAsk::Withdraw { .. }
        | EngineAsk::Renew { .. } => {}
    }
}

pub(crate) fn ask(machine: &mut Machine, now: Moment, engine: u32, ask: EngineAsk, out: &mut Vec<AgentEffect>) {
    match ask {
        EngineAsk::Uses { model, package, beside } => {
            register(
                machine,
                now,
                &ModelUsing { engine, number: model, package: &package, beside: beside.as_ref() },
                out,
            );
        }
        EngineAsk::Waits(waits) => owes(machine, now, engine, &waits),
        EngineAsk::Sought { models } => seek_all(machine, now, engine, &models),
        EngineAsk::Call(asked) => call(machine, now, engine, asked, out),
        EngineAsk::Withdraw { id } => withdraw(machine, now, engine, Some(id)),
        EngineAsk::Renew { model } => renew(machine, now, engine, model, out),
        of_the_engine @ (EngineAsk::Join { .. }
        | EngineAsk::Works { .. }
        | EngineAsk::Status
        | EngineAsk::Bye
        | EngineAsk::End
        | EngineAsk::Close { .. }) => attend(machine, now, engine, &of_the_engine, out),
    }
}

pub(crate) fn leave(machine: &mut Machine, now: Moment, engine: u32) {
    let Some(seat) = machine.engines.remove(&engine) else { return };
    withdraw(machine, now, engine, None);
    for hosted in machine.workers.values_mut().flat_map(|worker| worker.hosted.values_mut()) {
        hosted.served.remove(&engine);
    }
    for model in seat.uses.values() {
        rebacklog(machine, now, *model);
        let alone_sought =
            seat.sought.contains(model) && !machine.engines.values().any(|other| other.sought.contains(model));
        if alone_sought || machine.users(*model).is_empty() {
            machine.planner.hear(now, Happening::Unsought { model: *model });
        }
    }
    rework(machine, now);
}
