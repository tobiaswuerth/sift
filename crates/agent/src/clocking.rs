use std::time::Duration;

use sift_core::num::real;
use sift_core::time::Moment;
use sift_plan::hosting::{Hosting, ModelId};
use sift_plan::planner::Happening;

use crate::hands::Hand;
use crate::known::shares_turns;
use crate::machine::{AgentEffect, Machine, Stale};
use crate::telling::facts_told;

const SECOND: f64 = 1_000_000.0;

pub(crate) struct Ran {
    pub(crate) at: Hosting,
    pub(crate) units: u64,
    pub(crate) micros: u64,
}

pub(crate) fn clock(machine: &mut Machine, now: Moment, ran: &Ran, out: &mut Vec<AgentEffect>) {
    let Ran { at, units, micros } = *ran;
    machine.planner.hear(now, Happening::Ran { hosting: at, units, took: Duration::from_micros(micros) });
    let draining = machine.planner.draining().contains(&at);
    machine.mark(if draining { Stale::Now } else { Stale::Fresh });
    let Some(hosted) = machine.hosted(at).filter(|_| units > 0) else { return };
    let each = real(micros) / SECOND / real(units);
    hosted.each = each;
    let Some(sizes) = hosted.sizes.as_mut() else { return };
    let before = sizes.asked();
    sizes.take(units, each);
    if sizes.choose() != before {
        out.extend(facts_told(machine, at.model));
    }
}

pub(crate) fn turns_shared(machine: &Machine, model: ModelId) -> bool {
    machine.registry.model(model).is_some_and(|known| shares_turns(known.package.kind))
}

pub(crate) struct TurnOver {
    pub(crate) at: Hosting,
    pub(crate) micros: u64,
    pub(crate) waits: bool,
}

pub(crate) fn end_turn(machine: &mut Machine, now: Moment, over: &TurnOver, out: &mut Vec<AgentEffect>) {
    let TurnOver { at, micros, waits } = *over;
    machine.hands.end(at.device, |hand| matches!(hand, Hand::Turn { model, .. } if *model == at.model));
    let shared = if turns_shared(machine, at.model) { micros } else { 0 };
    let Some(hosted) = machine.hosted(at) else { return };
    hosted.waits = waits;
    hosted.spent = hosted.spent.saturating_add(shared);
    let (done, spent) = (hosted.turned, hosted.spent);
    if done > 0 {
        hosted.turned = 0;
        hosted.spent = 0;
    }
    clock(machine, now, &Ran { at, units: done, micros: if done > 0 { spent } else { 0 } }, out);
}
