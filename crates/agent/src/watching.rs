use std::time::Duration;

use sift_core::time::Moment;
use sift_plan::hosting::Hosting;
use sift_plan::hung::silent;
use sift_plan::planner::load_began;

use crate::known::WorkerKey;
use crate::machine::{AgentEffect, Hand, Machine, WorkerSeat, first_in_turn, loads};
use crate::news::{WorkerEnd, WorkerLost, end};

pub const STILL_SAMPLES: u32 = 30;
pub const LONGEST_LOAD: Duration = Duration::from_mins(15);
pub const LONGEST_CALL: Duration = Duration::from_mins(10);
const SILENT: &str = "the model worker gave no sign for ten seconds and was ended";
const STUCK: &str = "the model worker did nothing for thirty seconds and was ended";
const LOAD_TOO_LONG: &str = "the load took more than fifteen minutes, and the model worker was ended";
const CALL_TOO_LONG: &str = "a call took more than ten minutes, and the model worker was ended";

fn at_work(machine: &Machine, worker: WorkerKey, seat: &WorkerSeat) -> bool {
    let model = machine.hands.get(&worker.device).map(Hand::model);
    loads(seat) || model.is_some_and(|model| seat.hosted.contains_key(&model))
}

#[derive(Clone, Copy)]
pub(crate) struct WorkerSampled {
    pub(crate) worker: WorkerKey,
    pub(crate) used: Option<u64>,
}

pub(crate) fn sample(machine: &mut Machine, now: Moment, sampled: WorkerSampled, out: &mut Vec<AgentEffect>) {
    let WorkerSampled { worker, used } = sampled;
    let working = machine.workers.get(&worker).is_some_and(|seat| at_work(machine, worker, seat));
    let Some(seat) = machine.workers.get_mut(&worker) else { return };
    let stood = working && used.is_some() && seat.used == used;
    seat.used = used;
    seat.still = if stood { seat.still.saturating_add(1) } else { 0 };
    if seat.still >= STILL_SAMPLES {
        end(machine, now, &WorkerLost { worker, how: WorkerEnd::Failed, why: STUCK }, out);
    }
}

fn past(since: Moment, now: Moment, longest: Duration) -> bool {
    now.since(since) > longest
}

fn too_long(machine: &Machine, now: Moment) -> Vec<WorkerLost<'static>> {
    let loading = machine.workers.keys().filter_map(|worker| {
        let load = first_in_turn(machine, *worker)?;
        let began = load_began(&machine.planner, Hosting { model: load, device: worker.device })?;
        let how = WorkerEnd::TooLong { load };
        past(began, now, LONGEST_LOAD).then_some(WorkerLost { worker: *worker, how, why: LOAD_TOO_LONG })
    });
    let calling = machine.hands.iter().filter(|(_, hand)| past(hand.since(), now, LONGEST_CALL));
    let calling = calling.filter_map(|(device, hand)| {
        let worker = machine.key(Hosting { model: hand.model(), device: *device })?;
        Some(WorkerLost { worker, how: WorkerEnd::Aside, why: CALL_TOO_LONG })
    });
    loading.chain(calling).collect()
}

pub(crate) fn watch(machine: &mut Machine, now: Moment, out: &mut Vec<AgentEffect>) {
    let quiet =
        |(worker, seat): &(&WorkerKey, &WorkerSeat)| at_work(machine, **worker, seat) && silent(seat.heard, now);
    let silenced = machine.workers.iter().filter(quiet);
    let silenced = silenced.map(|(worker, _)| WorkerLost { worker: *worker, how: WorkerEnd::Failed, why: SILENT });
    let ended: Vec<WorkerLost<'_>> = too_long(machine, now).into_iter().chain(silenced).collect();
    for lost in ended {
        end(machine, now, &lost, out);
    }
}
