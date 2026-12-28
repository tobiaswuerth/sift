use std::time::Duration;

use sift_core::num::real;
use sift_core::time::Moment;
use sift_plan::hosting::{Hosting, ModelId};
use sift_plan::hung::silent;
use sift_plan::lodgings::Supply;
use sift_plan::planner::Happening;
use sift_plan::sizes::CallSizes;
use sift_proto::agent::AgentTold;
use sift_proto::calls::ModelAnswer;
use sift_proto::worker::{ModelFacts, ModelKind, VERSION, WorkerNews, WorkerOrder};

use crate::asks::rebacklog;
use crate::calls::{HeldAt, InHandCall, QueuedCall};
use crate::folders::supply;
use crate::known::{LoadTried, WorkerKey, folders_of};
use crate::machine::{AgentEffect, Hand, LoadCompany, Machine, Stale, Stands};
use crate::telling::facts_told;

const WORKER_OTHER_RELEASE: &str = "the model worker is of another release of sift than its agent";
const LOST_BEFORE_FAILED: u32 = 2;
const SECOND: f64 = 1_000_000.0;
const HUNG: &str = "the model worker gave no sign for ten seconds and was ended";
const CALL_OVERDUE: &str =
    "a call took ten times as long as calls of this model take here, and the model worker was ended";
const LOAD_OVERDUE: &str =
    "the load took ten times as long as a load of this model ever took here, and the model worker was ended";

const fn hosting(worker: WorkerKey, model: u32) -> Hosting {
    Hosting { model: ModelId(model), device: worker.device }
}

fn settle(machine: &mut Machine, now: Moment, at: Hosting, out: &mut Vec<AgentEffect>) {
    let Some(hosted) = machine.hosted(at) else { return };
    let Stands::Loading { since } = hosted.stands else { return };
    if !hosted.beside || hosted.facts.is_none() {
        return;
    }
    hosted.loaded_in = now.since(since);
    hosted.stands = Stands::In;
    machine.planner.hear(now, Happening::Loaded { hosting: at });
    out.extend(facts_told(machine, at.model));
    machine.mark(Stale::Now);
}

struct LoadedNews {
    worker: WorkerKey,
    model: u32,
    facts: ModelFacts,
}

fn land_load(machine: &mut Machine, now: Moment, news: LoadedNews, out: &mut Vec<AgentEffect>) {
    let LoadedNews { worker, model, facts } = news;
    let own = hosting(worker, model);
    let lines = machine.registry.model(own.model).is_some_and(|known| known.package.kind == ModelKind::Lines);
    let Some(seat) = machine.workers.get_mut(&worker) else { return };
    if !lines {
        seat.hosted.entry(own.model).and_modify(|hosted| {
            hosted.sizes = Some(CallSizes::new(facts.sizes.clone()));
            hosted.facts = Some(facts);
        });
        machine.registry.record(own, LoadTried::Landed);
        return settle(machine, now, own, out);
    }
    let companion = |layout: &ModelId| machine.registry.model(*layout).and_then(|known| known.beside);
    let mut paired: Vec<ModelId> = Vec::new();
    for (layout, hosted) in seat.hosted.iter_mut().filter(|(layout, _)| companion(layout) == Some(own.model)) {
        hosted.beside = true;
        paired.push(*layout);
    }
    for layout in paired {
        settle(machine, now, Hosting { model: layout, device: worker.device }, out);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FoldersNow {
    Same,
    Others,
}

fn vacate(machine: &mut Machine, now: Moment, at: Hosting, out: &mut Vec<AgentEffect>) -> FoldersNow {
    let Some(key) = machine.key(at) else { return FoldersNow::Others };
    let Some(seat) = machine.workers.get_mut(&key) else { return FoldersNow::Others };
    let Some(left) = seat.hosted.remove(&at.model) else { return FoldersNow::Others };
    let empty = seat.hosted.is_empty();
    machine.planner.hear(now, Happening::Unloaded { hosting: at });
    let folders = if left.folders == folders_of(&machine.registry, at.model) {
        FoldersNow::Same
    } else {
        machine.planner.supply(now, Supply::Unpriced { hosting: at });
        FoldersNow::Others
    };
    machine.reasons.remove(&at);
    if machine.hands.get(&at.device).is_some_and(|hand| matches!(hand, Hand::Turn { model, .. } if *model == at.model))
    {
        machine.hands.remove(&at.device);
    }
    if empty {
        machine.workers.remove(&key);
        out.push(AgentEffect::End { worker: key });
    }
    out.extend(facts_told(machine, at.model));
    machine.mark(Stale::Now);
    folders
}

fn give_up(machine: &mut Machine, held: InHandCall, model: u32, reason: &str, out: &mut Vec<AgentEffect>) {
    let InHandCall { call, hosting: at, sound, withdrawn, .. } = held;
    if withdrawn {
        return;
    }
    let lost = call.lost.saturating_add(1);
    if sound || lost >= LOST_BEFORE_FAILED {
        let told = AgentTold::Failed { call: call.id, model, reason: reason.to_owned() };
        out.push(AgentEffect::Tell { engine: call.engine, told });
    } else {
        machine.calls.requeue(at.model, QueuedCall { lost, ..call });
    }
}

fn lose(machine: &mut Machine, now: Moment, at: Hosting, reason: &str, out: &mut Vec<AgentEffect>) -> FoldersNow {
    let lost = machine.calls.drain(|held| held.hosting == at);
    if machine.hands.get(&at.device).is_some_and(|hand| matches!(hand, Hand::Call { model, .. } if *model == at.model))
    {
        machine.hands.remove(&at.device);
    }
    let strained = lost.iter().any(|held| !held.sound);
    if strained {
        machine.planner.supply(now, Supply::Strained { hosting: at });
    }
    for held in lost.into_iter().map(|held| InHandCall { sound: !strained, ..held }) {
        let number = machine.engines.get(&held.call.engine).and_then(|seat| seat.number(at.model)).unwrap_or(0);
        give_up(machine, held, number, reason, out);
    }
    let folders = vacate(machine, now, at, out);
    rebacklog(machine, now, at.model);
    folders
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LoadBlame {
    Worker,
    Load,
}

struct LoadLost<'a> {
    at: Hosting,
    reason: &'a str,
    blame: LoadBlame,
}

#[derive(Clone, Copy)]
struct LoadHeld {
    size: u32,
    company: LoadCompany,
}

fn judge(machine: &mut Machine, now: Moment, lost: &LoadLost<'_>, held: LoadHeld) {
    let LoadLost { at, reason, blame } = *lost;
    let LoadHeld { size, company } = held;
    let lost_before = machine.registry.model(at.model).and_then(|known| known.tried.get(&at.device));
    let lost_before = lost_before.is_some_and(|there| there.lost);
    let tried = if blame == LoadBlame::Worker && !lost_before {
        LoadTried::Lost
    } else if company == LoadCompany::Alone {
        LoadTried::Refused { size, reason }
    } else {
        machine.planner.supply(now, Supply::Crowded { hosting: at, size });
        LoadTried::Crowded { reason }
    };
    machine.registry.record(at, tried);
}

fn unload(machine: &mut Machine, now: Moment, lost: &LoadLost<'_>, out: &mut Vec<AgentEffect>) {
    let LoadLost { at, reason, .. } = *lost;
    let loading = machine.hosted(at).filter(|hosted| matches!(hosted.stands, Stands::Loading { .. }));
    let loading = loading.map(|hosted| LoadHeld { size: hosted.size, company: hosted.company });
    let folders = lose(machine, now, at, reason, out);
    if let Some(held) = loading.filter(|_| folders == FoldersNow::Same) {
        judge(machine, now, lost, held);
    }
    supply(machine, now, at);
}

struct Ran {
    at: Hosting,
    units: u64,
    micros: u64,
}

fn clock(machine: &mut Machine, now: Moment, ran: &Ran, out: &mut Vec<AgentEffect>) {
    let Ran { at, units, micros } = *ran;
    machine.planner.hear(now, Happening::Ran { hosting: at, units, took: Duration::from_micros(micros) });
    let draining = machine.planner.draining().contains(&at);
    machine.mark(if draining { Stale::Now } else { Stale::Fresh });
    let Some(hosted) = machine.hosted(at).filter(|_| units > 0) else { return };
    let each = real(micros) / SECOND / real(units);
    hosted.each = each;
    hosted.slowest = hosted.slowest.max(each);
    let Some(sizes) = hosted.sizes.as_mut() else { return };
    let before = sizes.asked();
    sizes.take(units, each);
    if sizes.choose() != before {
        out.extend(facts_told(machine, at.model));
    }
}

fn land_answer(machine: &mut Machine, now: Moment, answer: ModelAnswer, out: &mut Vec<AgentEffect>) {
    let Some(held) = machine.calls.land(answer.id) else { return };
    let at = held.hosting;
    if held.place == HeldAt::Pool {
        if let Some(hosted) = machine.hosted(at) {
            hosted.pooled = hosted.pooled.saturating_sub(1);
            hosted.turned = hosted.turned.saturating_add(1);
        }
        machine.planner.hear(now, Happening::Over { hosting: at });
        let drained = machine.planner.draining().contains(&at);
        machine.mark(if drained { Stale::Now } else { Stale::Fresh });
    } else {
        machine.hands.remove(&at.device);
        clock(machine, now, &Ran { at, units: held.call.units, micros: answer.micros }, out);
    }
    let joined = machine.engines.contains_key(&held.call.engine);
    if let Some(hosted) = machine.hosted(at).filter(|_| joined) {
        hosted.serve(held.call.engine);
    }
    if !held.withdrawn {
        let told = AgentTold::Answer(ModelAnswer { id: held.call.id, micros: answer.micros, work: answer.work });
        out.push(AgentEffect::Tell { engine: held.call.engine, told });
    }
}

struct TurnOver {
    at: Hosting,
    micros: u64,
    waits: bool,
}

fn end_turn(machine: &mut Machine, now: Moment, over: &TurnOver, out: &mut Vec<AgentEffect>) {
    let TurnOver { at, micros, waits } = *over;
    machine.hands.remove(&at.device);
    let Some(hosted) = machine.hosted(at) else { return };
    hosted.waits = waits;
    hosted.longest_turn = hosted.longest_turn.max(Duration::from_micros(micros));
    hosted.spent = hosted.spent.saturating_add(micros);
    let (done, spent) = (hosted.turned, hosted.spent);
    if done > 0 {
        hosted.turned = 0;
        hosted.spent = 0;
    }
    clock(machine, now, &Ran { at, units: done, micros: if done > 0 { spent } else { 0 } }, out);
}

struct CallRefused {
    call: u64,
    reason: String,
}

fn land_refusal(machine: &mut Machine, now: Moment, refused: CallRefused, out: &mut Vec<AgentEffect>) {
    let CallRefused { call, reason } = refused;
    let Some(held) = machine.calls.land(call) else { return };
    if held.place == HeldAt::Pool {
        if let Some(hosted) = machine.hosted(held.hosting) {
            hosted.pooled = hosted.pooled.saturating_sub(1);
        }
    } else {
        machine.hands.remove(&held.hosting.device);
    }
    machine.planner.hear(now, Happening::Over { hosting: held.hosting });
    let drained = machine.planner.draining().contains(&held.hosting);
    machine.mark(if drained { Stale::Now } else { Stale::Fresh });
    if held.withdrawn {
        return;
    }
    let stays = machine.hosted(held.hosting).is_some_and(|hosted| hosted.stands == Stands::In);
    if stays {
        let told = AgentTold::Refused { call: held.call.id, reason };
        return out.push(AgentEffect::Tell { engine: held.call.engine, told });
    }
    machine.calls.requeue(held.hosting.model, held.call);
    rebacklog(machine, now, held.hosting.model);
    machine.await_work(held.hosting.model);
}

fn hear_aside(machine: &mut Machine, now: Moment, worker: WorkerKey, news: WorkerNews, out: &mut Vec<AgentEffect>) {
    let Some(seat) = machine.workers.get_mut(&worker) else { return };
    match news {
        WorkerNews::Sign(sign) => seat.steps = sign.loading.into_iter().map(|step| (step.model, step)).collect(),
        WorkerNews::More { model, .. } => {
            out.push(AgentEffect::Order { worker, order: WorkerOrder::Grant { model, bytes: 0 } });
        }
        WorkerNews::Waits { model } => {
            seat.hosted.entry(ModelId(model)).and_modify(|hosted| hosted.waits = true);
        }
        WorkerNews::Turned { model, micros, waits } => {
            end_turn(machine, now, &TurnOver { at: hosting(worker, model), micros, waits }, out);
        }
        WorkerNews::Greeted { version } if version != VERSION => end(machine, now, worker, WORKER_OTHER_RELEASE, out),
        WorkerNews::Greeted { .. }
        | WorkerNews::Loaded { .. }
        | WorkerNews::Unloaded { .. }
        | WorkerNews::Answer(_)
        | WorkerNews::Failed { .. }
        | WorkerNews::Refused { .. } => {}
    }
}

pub(crate) fn hear(
    machine: &mut Machine,
    now: Moment,
    worker: WorkerKey,
    news: WorkerNews,
    out: &mut Vec<AgentEffect>,
) {
    let Some(seat) = machine.workers.get_mut(&worker) else { return };
    seat.heard = now;
    match news {
        WorkerNews::Loaded { model, facts, .. } => land_load(machine, now, LoadedNews { worker, model, facts }, out),
        WorkerNews::Unloaded { model } => {
            let at = hosting(worker, model);
            vacate(machine, now, at, out);
            supply(machine, now, at);
        }
        WorkerNews::Answer(answer) => land_answer(machine, now, answer, out),
        WorkerNews::Failed { call: 0, model: 0, reason } => end(machine, now, worker, &reason, out),
        WorkerNews::Failed { model, reason, .. } => {
            let owner = owning(machine, worker, ModelId(model));
            let at = Hosting { model: owner, device: worker.device };
            unload(machine, now, &LoadLost { at, reason: &reason, blame: LoadBlame::Load }, out);
        }
        WorkerNews::Refused { call, reason } => land_refusal(machine, now, CallRefused { call, reason }, out),
        aside @ (WorkerNews::Greeted { .. }
        | WorkerNews::Sign(_)
        | WorkerNews::More { .. }
        | WorkerNews::Waits { .. }
        | WorkerNews::Turned { .. }) => hear_aside(machine, now, worker, aside, out),
    }
}

fn owning(machine: &Machine, worker: WorkerKey, model: ModelId) -> ModelId {
    let Some(seat) = machine.workers.get(&worker) else { return model };
    let beside = |hosted: &&ModelId| machine.registry.model(**hosted).is_some_and(|known| known.beside == Some(model));
    seat.hosted.keys().find(beside).copied().unwrap_or(model)
}

pub(crate) fn end(machine: &mut Machine, now: Moment, worker: WorkerKey, why: &str, out: &mut Vec<AgentEffect>) {
    let Some(seat) = machine.workers.get(&worker) else { return };
    let hosted: Vec<Hosting> =
        seat.hosted.keys().map(|model| Hosting { model: *model, device: worker.device }).collect();
    let in_hand = machine.hands.get(&worker.device).is_some_and(|hand| seat.hosted.contains_key(&hand.model()));
    let at_work = in_hand || seat.hosted.values().any(|held| held.pooled > 0);
    let loads = seat.hosted.values().filter(|held| matches!(held.stands, Stands::Loading { .. })).count();
    let blame = if loads == 1 && !at_work { LoadBlame::Load } else { LoadBlame::Worker };
    for at in hosted {
        unload(machine, now, &LoadLost { at, reason: why, blame }, out);
    }
}

fn end_overdue(machine: &mut Machine, now: Moment, loading: Hosting, out: &mut Vec<AgentEffect>) {
    let Some(worker) = machine.key(loading) else { return };
    let beside: Vec<ModelId> =
        machine.workers.get(&worker).map_or_default(|seat| seat.hosted.keys().copied().collect());
    for model in beside.into_iter().filter(|model| *model != loading.model) {
        let at = Hosting { model, device: worker.device };
        unload(machine, now, &LoadLost { at, reason: LOAD_OVERDUE, blame: LoadBlame::Worker }, out);
    }
    unload(machine, now, &LoadLost { at: loading, reason: LOAD_OVERDUE, blame: LoadBlame::Load }, out);
    end(machine, now, worker, LOAD_OVERDUE, out);
}

pub(crate) fn watch(machine: &mut Machine, now: Moment, out: &mut Vec<AgentEffect>) {
    let at_work = |key: &WorkerKey, seat: &crate::machine::WorkerSeat| {
        let loading = seat.hosted.values().any(|hosted| matches!(hosted.stands, Stands::Loading { .. }));
        let model = machine.hands.get(&key.device).map(Hand::model);
        loading || model.is_some_and(|model| seat.hosted.contains_key(&model))
    };
    let slow = machine.planner.overdue(now);
    let late = machine.hands.iter().filter(|(_, hand)| hand.late() <= now);
    let late = late.filter_map(|(device, hand)| machine.key(Hosting { model: hand.model(), device: *device }));
    let late: Vec<WorkerKey> = late.collect();
    let silenced = machine.workers.iter().filter(|(key, seat)| at_work(key, seat) && silent(seat.heard, now));
    let hung: Vec<WorkerKey> = silenced.map(|(key, _)| *key).collect();
    for loading in slow {
        end_overdue(machine, now, loading, out);
    }
    for worker in late {
        end(machine, now, worker, CALL_OVERDUE, out);
    }
    for worker in hung {
        end(machine, now, worker, HUNG, out);
    }
}
