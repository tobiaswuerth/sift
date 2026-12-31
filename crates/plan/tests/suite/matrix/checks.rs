use std::collections::BTreeMap;

use sift_core::time::Moment;
use sift_plan::hosting::{DeviceId, Hosting};
use sift_plan::planner::Reason;

use crate::world::Event;

use super::loads::Guessed;
use super::run::{Cell, Outcome};
use super::tables::{Churn, PROCESSOR, Reading};

const MOST_REFUSED: usize = 2;

type Findings = Vec<String>;

fn named(cell: &Cell) -> String {
    let guessed = match cell.guessed {
        Guessed::Exact => "exact",
        Guessed::Mixed => "mixed",
        Guessed::Slow => "told slow",
        Guessed::Fast => "told fast",
        Guessed::Large => "told large",
        Guessed::Small => "told small",
    };
    format!("{} | {} | {} | {guessed} | seed {}", cell.rig.name, cell.models.name, cell.workload.name, cell.seed)
}

fn assert_no_fault(cell: &Cell, told: &Outcome, part: &str, property: &str, findings: &mut Findings) {
    if let Some(fault) = told.told.faults.iter().find(|fault| fault.contains(part)) {
        findings.push(format!("{property} [{}] {fault}", named(cell)));
    }
}

fn assert_budget(cell: &Cell, outcome: &Outcome, findings: &mut Findings) {
    if cell.guessed != Guessed::Small {
        assert_no_fault(cell, outcome, "leaves less than a tenth", "P1", findings);
    }
    assert_no_fault(cell, outcome, "budget:", "P1", findings);
}

fn assert_search_first(cell: &Cell, outcome: &Outcome, findings: &mut Findings) {
    assert_no_fault(cell, outcome, "bulk call starts", "P2", findings);
    if let Some(fault) = outcome.told.delayed.first() {
        findings.push(format!("P2-loading [{}] {fault}", named(cell)));
    }
    let slowest = outcome.told.searched.iter().max().copied().unwrap_or_default();
    if outcome.unanswered > 0 || slowest > outcome.search_bound {
        let bound = outcome.search_bound;
        let unanswered = outcome.unanswered;
        findings.push(format!("P2 [{}] slowest {slowest:?} of {bound:?}, unanswered {unanswered}", named(cell)));
    }
}

fn assert_nothing_starves(cell: &Cell, outcome: &Outcome, findings: &mut Findings) {
    if let Some(late) = outcome.late {
        let left: Vec<_> = outcome.waiting.iter().filter(|(_, units)| **units > 0).collect();
        findings.push(format!("P3 [{}] after {late:?} there still waits {left:?}", named(cell)));
    }
}

fn assert_every_piece_ends(cell: &Cell, outcome: &Outcome, findings: &mut Findings) {
    for (model, given) in &outcome.given {
        let done = outcome.told.done.get(model).copied().unwrap_or(0);
        let waits = outcome.waiting.get(model).copied().unwrap_or(0);
        let fits = outcome.fits.contains(model);
        let lost = outcome.late.is_none() && done.saturating_add(waits) != *given;
        if lost || done > *given {
            findings.push(format!("P4 [{}] {model:?}: given {given}, done {done}, waiting {waits}", named(cell)));
        }
        let loaded = outcome.told.loads.iter().any(|hosting| hosting.model == *model);
        let steady = matches!(cell.rig.churn, Churn::Steady | Churn::Held { .. } | Churn::Filled { .. });
        if !fits && loaded && done == 0 && cell.guessed != Guessed::Small && steady {
            findings.push(format!("P4 [{}] {model:?} fits nowhere and is loaded", named(cell)));
        }
    }
    assert_no_fault(cell, outcome, "while it runs a call", "P4", findings);
}

#[derive(Clone, Copy)]
struct Stint {
    loaded: usize,
    left: Option<(usize, Reason)>,
}

fn displaced(events: &[(Moment, Event)], device: DeviceId, hosting: Hosting, stint: Stint) -> bool {
    let Some((left, _)) = stint.left else { return true };
    let after = events.iter().enumerate().skip(stint.loaded);
    let mut others = after.filter_map(|(place, (_, event))| match event {
        Event::Began(other, _) if *other == hosting => Some(true),
        Event::Began(other, _) if other.device == device && place > left => Some(true),
        Event::Changed => Some(true),
        Event::Asked if stint.left.is_some_and(|gone| gone.1 == Reason::Rest) && place > left => Some(true),
        Event::Load(..) | Event::Refused(..) | Event::Unload(..) | Event::Began(..) | Event::Asked => None,
    });
    others.next().is_some()
}

fn crowded_out(events: &[(Moment, Event)], hosting: Hosting, size: u32, stint: Stint) -> bool {
    let Some((left, _)) = stint.left else { return false };
    let resized = matches!(events.get(stint.loaded), Some((_, Event::Load(_, before))) if *before != size);
    let taken = |(_, event): &(Moment, Event)| matches!(event, Event::Load(other, _) if *other != hosting && other.device == hosting.device);
    resized || events.iter().skip(left).any(taken)
}

fn thrashed(cell: &Cell, events: &[(Moment, Event)]) -> Option<String> {
    let unread = |device: DeviceId| cell.rig.reading == Reading::CardsAlone && device == PROCESSOR;
    let mut stints: BTreeMap<Hosting, Stint> = BTreeMap::new();
    for (place, (at, event)) in events.iter().enumerate() {
        match event {
            Event::Load(hosting, size) => {
                let before = stints.insert(*hosting, Stint { loaded: place, left: None });
                let idle = before.is_some_and(|stint| {
                    let past = events.get(..place).unwrap_or_default();
                    let excused = unread(hosting.device) && crowded_out(past, *hosting, *size, stint);
                    !excused && !displaced(past, hosting.device, *hosting, stint)
                });
                if idle {
                    let why = before.and_then(|stint| stint.left).map(|left| left.1);
                    return Some(format!(
                        "{at:?}: {hosting:?} loads again (size {size}) after {why:?} with nothing run between, before {:?}",
                        events.get(before.map_or(0, |stint| stint.loaded))
                    ));
                }
            }
            Event::Unload(hosting, reason) => {
                if let Some(stint) = stints.get_mut(hosting) {
                    stint.left = Some((place, *reason));
                }
            }
            Event::Refused(..) | Event::Began(..) | Event::Changed | Event::Asked => {}
        }
    }
    None
}

fn assert_no_thrash(cell: &Cell, outcome: &Outcome, findings: &mut Findings) {
    if let Some(thrash) = thrashed(cell, &outcome.told.events) {
        findings.push(format!("P5 [{}] {thrash}", named(cell)));
    }
    let count = |wanted: fn(&Event) -> bool| outcome.told.events.iter().filter(|(_, event)| wanted(event)).count();
    let loads = count(|event| matches!(event, Event::Load(..)));
    let calls = count(|event| matches!(event, Event::Began(..)));
    if loads > calls.saturating_add(10) {
        findings.push(format!("P5 [{}] {loads} loads for {calls} calls", named(cell)));
    }
}

pub(crate) fn copies_in_vain(events: &[(Moment, Event)]) -> Vec<(Moment, Hosting)> {
    let mut lying: BTreeMap<Hosting, Option<Moment>> = BTreeMap::new();
    let mut vain = Vec::new();
    for (at, event) in events {
        match event {
            Event::Load(hosting, _) => {
                let beside = lying.keys().any(|other| other.model == hosting.model && other.device != hosting.device);
                lying.insert(*hosting, beside.then_some(*at));
            }
            Event::Began(hosting, _) => {
                lying.insert(*hosting, None);
            }
            Event::Unload(hosting, _) => vain.extend(lying.remove(hosting).flatten().map(|since| (since, *hosting))),
            Event::Changed | Event::Asked => lying.values_mut().for_each(|since| *since = None),
            Event::Refused(..) => {}
        }
    }
    vain
}

fn assert_no_copy_in_vain(cell: &Cell, outcome: &Outcome, findings: &mut Findings) {
    let equal = cell.rig.cards.iter().all(|size| cell.rig.cards.first() == Some(size));
    let vain = if equal && cell.guessed == Guessed::Exact { copies_in_vain(&outcome.told.events) } else { Vec::new() };
    if let Some((at, hosting)) = vain.first() {
        let count = vain.len();
        findings.push(format!("P9 [{}] {count} copies ran nothing, first {hosting:?} at {at:?}", named(cell)));
    }
}

fn assert_no_form_is_refused_again_and_again(cell: &Cell, outcome: &Outcome, findings: &mut Findings) {
    let mut refused: BTreeMap<(Hosting, u32), usize> = BTreeMap::new();
    for (_, event) in &outcome.told.events {
        if let Event::Refused(hosting, size) = event {
            let times = refused.entry((*hosting, *size)).or_default();
            *times = times.saturating_add(1);
        }
    }
    let often = refused.iter().filter(|(_, times)| **times > MOST_REFUSED && cell.guessed != Guessed::Small);
    for (form, times) in often {
        findings.push(format!("P8 [{}] {form:?} was refused {times} times", named(cell)));
    }
}

fn assert_no_idle_device(cell: &Cell, outcome: &Outcome, findings: &mut Findings) {
    assert_no_fault(cell, outcome, "idle:", "P6", findings);
    assert_no_fault(cell, outcome, "idles while work waits", "P6", findings);
}

fn assert_replay(cell: &Cell, outcome: &Outcome, again: &Outcome, findings: &mut Findings) {
    if outcome.told.events != again.told.events {
        findings.push(format!("P7 [{}] two runs differ", named(cell)));
    }
}

pub(crate) fn assert_properties(cell: &Cell, outcome: &Outcome, again: &Outcome, findings: &mut Findings) {
    assert_budget(cell, outcome, findings);
    assert_search_first(cell, outcome, findings);
    assert_nothing_starves(cell, outcome, findings);
    assert_every_piece_ends(cell, outcome, findings);
    assert_no_thrash(cell, outcome, findings);
    assert_no_copy_in_vain(cell, outcome, findings);
    assert_no_idle_device(cell, outcome, findings);
    assert_no_form_is_refused_again_and_again(cell, outcome, findings);
    assert_replay(cell, outcome, again, findings);
}
