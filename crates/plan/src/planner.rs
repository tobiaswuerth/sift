use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use sift_core::time::Moment;

use crate::backlog::Backlog;
use crate::demand::{SoughtModels, Stay, WorkDemand};
use crate::hosting::{DeviceId, Hosting, MOST_HOSTED, ModelId};
use crate::ledger::FormRoom;
use crate::lodgings::{Carry, FormWanted, Lodgings, QuartersAt, Supply, held_on, offer, room_on, strained_on};
use crate::measure::Measure;
use crate::prices::{Lodged, Quarters};
use crate::reckoning::{Directive, due};
use crate::shifts::replanned;
use crate::situation::{Situation, Standings};

pub const FIRST_MARGIN: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Happening {
    Waits { model: ModelId, backlog: Backlog },
    Sought { model: ModelId, stay: Duration },
    Unsought { model: ModelId },
    Loaded { hosting: Hosting },
    Unloaded { hosting: Hosting },
    Began { hosting: Hosting },
    Over { hosting: Hosting },
    Ran { hosting: Hosting, units: u64, took: Duration },
    Works { busy: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Search,
    Work,
    Room,
    Short { bytes: u64 },
    Rest,
    Spare,
    Unsound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reasoned {
    pub directive: Directive,
    pub reason: Reason,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Planner {
    lodgings: Lodgings,
    demand: WorkDemand,
    sought: SoughtModels,
    standings: Standings,
    error: Measure,
    horizon: Duration,
    busy: bool,
    draining: BTreeSet<Hosting>,
}

fn stands(lodgings: &Lodgings, model: ModelId) -> bool {
    let lodged = |lodging: QuartersAt<'_>| {
        lodging.hosting.model == model && matches!(lodging.quarters.lodged(), Lodged::In { .. })
    };
    lodgings.quarters().any(lodged)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormAt {
    pub hosting: Hosting,
    pub size: u32,
}

#[must_use]
pub fn held_at(planner: &Planner, hosting: Hosting) -> u64 {
    held_on(&planner.lodgings, hosting)
}

#[must_use]
pub fn strained(planner: &Planner, device: DeviceId) -> bool {
    strained_on(&planner.lodgings, device)
}

#[must_use]
pub fn form_room(planner: &Planner, form: FormAt, now: Moment) -> FormRoom {
    let FormAt { hosting, size } = form;
    room_on(&planner.lodgings, &FormWanted { hosting, size, now, horizon: planner.horizon })
}

fn margin(error: &Measure) -> f64 {
    let seen = error.whole();
    seen.mean().filter(|_| seen.count() > 1).map_or(FIRST_MARGIN, |mean| mean.abs() + seen.spread())
}

impl Planner {
    pub fn supply(&mut self, now: Moment, supply: Supply) {
        let went = matches!(supply, Supply::Went { .. });
        self.lodgings.supply(now, supply);
        if went {
            self.standings = Standings::of(&self.lodgings.staying());
        }
    }

    pub fn hear(&mut self, now: Moment, happening: Happening) {
        let off = match happening {
            Happening::Waits { model, backlog } => return self.demand.owe(model, backlog),
            Happening::Sought { model, stay } => {
                let stay = Stay { span: stay, stands: stands(&self.lodgings, model) };
                return self.sought.seek(model, now, stay);
            }
            Happening::Unsought { model } => return self.sought.unseek(model),
            Happening::Began { hosting } => return self.demand.begin(hosting),
            Happening::Over { hosting } => {
                self.sought.serve(hosting.model, Some(now));
                return self.demand.end(hosting);
            }
            Happening::Works { busy } => return self.busy = busy,
            Happening::Unloaded { hosting } => {
                self.demand.forget(hosting);
                return self.lodgings.vacate(hosting, now);
            }
            Happening::Loaded { hosting } => {
                self.sought.stand(hosting.model, now);
                self.lodgings.settle(hosting, now)
            }
            Happening::Ran { hosting, units, took } => {
                self.sought.serve(hosting.model, (units > 0).then_some(now));
                self.demand.end(hosting);
                self.demand.record(hosting.model, units);
                self.lodgings.clock(hosting, units, took)
            }
        };
        if let Some(ratio) = off {
            self.error.take(ratio - 1.0);
        }
    }

    #[must_use]
    pub fn situation(&self, now: Moment) -> Situation {
        let mut pressing = self.sought.unanswered(now);
        pressing.extend(self.demand.called());
        let untried = self.lodgings.quarters().filter(|lodging| lodging.quarters.untried(now));
        let footings = |lodging: QuartersAt<'_>| (lodging.hosting, lodging.quarters.footings(now));
        Situation {
            now,
            budgets: self.lodgings.ledgers().budgets(now, self.horizon),
            footings: self.lodgings.quarters().map(footings).collect(),
            loaded: self.lodgings.staying(),
            engaged: self.demand.engaged(),
            backlogs: self.demand.backlogs(),
            calls: self.demand.calls().clone(),
            wanted: self.sought.models(now),
            pressing,
            untried: untried.map(|lodging| lodging.hosting).collect(),
        }
    }

    #[must_use]
    pub fn overdue(&self, now: Moment) -> Vec<Hosting> {
        let late = self.lodgings.quarters().filter(|lodging| lodging.quarters.overdue(now));
        late.map(|lodging| lodging.hosting).collect()
    }

    #[must_use]
    pub const fn draining(&self) -> &BTreeSet<Hosting> {
        &self.draining
    }

    pub fn release(&mut self, hosting: Hosting, now: Moment) -> bool {
        self.lodgings.carry(Directive::Unload { hosting }, now) == Carry::Done
    }

    pub fn lapse(&mut self, now: Moment) -> bool {
        self.sought.lapse(now)
    }

    fn relief(&self, situation: &Situation) -> Vec<Reasoned> {
        let mut short = short_beyond(&self.lodgings, &self.draining);
        let mut told = Vec::new();
        let leavers = leavers(&self.lodgings, situation).into_iter();
        for leaver in leavers.filter(|leaver| !self.draining.contains(&leaver.hosting)) {
            let lacking = short.entry(leaver.hosting.device).or_insert(0);
            let reason = if *lacking > 0 { Reason::Short { bytes: *lacking } } else { Reason::Rest };
            if *lacking > 0 && leaver.owed_call && own_making(&self.lodgings, leaver.hosting.device, *lacking) {
                continue;
            }
            if *lacking > 0 || (leaver.class == 0 && !self.busy && !leaver.engaged) {
                *lacking = lacking.saturating_sub(leaver.bytes);
                told.push(Reasoned { directive: Directive::Unload { hosting: leaver.hosting }, reason });
            }
        }
        let spared = spared(self, &told);
        told.extend(spared);
        told
    }

    pub fn direct(&mut self, now: Moment) -> Vec<Reasoned> {
        offer(&mut self.lodgings, now, self.horizon);
        let situation = self.situation(now);
        let planned = replanned(&situation, &self.standings, margin(&self.error));
        self.horizon = Duration::try_from_secs_f64(planned.reckoned.end).unwrap_or(Duration::MAX);
        self.standings = planned.standings;
        let reasoned = |directive: Directive| {
            let sought = situation.pressing.contains(&directive.hosting().model);
            let reason = match directive {
                Directive::Load { .. } if sought => Reason::Search,
                Directive::Load { .. } => Reason::Work,
                Directive::Unload { .. } => Reason::Room,
            };
            Reasoned { directive, reason }
        };
        let asked: Vec<Reasoned> = due(&situation, &self.standings).into_iter().map(reasoned).collect();
        self.draining.clear();
        let mut told = self.carried(asked, &situation, now);
        let relief = self.relief(&situation);
        told.extend(self.carried(relief, &situation, now));
        told
    }

    fn carried(&mut self, asked: Vec<Reasoned>, situation: &Situation, now: Moment) -> Vec<Reasoned> {
        let mut unfunded: Vec<DeviceId> = Vec::new();
        let mut told = Vec::new();
        for one in asked {
            let hosting = one.directive.hosting();
            let load = matches!(one.directive, Directive::Load { .. });
            if load && unfunded.contains(&hosting.device) {
                continue;
            }
            let deferred = !load && situation.engaged.contains(&hosting);
            if deferred && self.draining.len() < MOST_HOSTED {
                self.draining.insert(hosting);
            }
            if deferred {
                continue;
            }
            match self.lodgings.carry(one.directive, now) {
                Carry::Done => told.push(one),
                Carry::Unfunded => unfunded.push(hosting.device),
                Carry::Moot => {}
            }
        }
        told
    }
}

fn spared(planner: &Planner, told: &[Reasoned]) -> Vec<Reasoned> {
    let leaving = |hosting: Hosting| {
        planner.draining.contains(&hosting) || told.iter().any(|one| one.directive.hosting() == hosting)
    };
    let lying = || {
        let lies = |lodging: &QuartersAt<'_>| matches!(lodging.quarters.lodged(), Lodged::In { .. });
        planner.lodgings.quarters().filter(lies).filter(|lodging| !leaving(lodging.hosting))
    };
    let stands =
        |lodging: &QuartersAt<'_>| lodging.quarters.lodged().size() == planner.standings.sized(lodging.hosting);
    let served = |model: ModelId| lying().any(|lodging| lodging.hosting.model == model && stands(&lodging));
    let beside = lying()
        .map(|lodging| lodging.hosting)
        .filter(|hosting| !hosting.on_card() && !planner.standings.stands(*hosting) && served(hosting.model));
    beside.map(|hosting| Reasoned { directive: Directive::Unload { hosting }, reason: Reason::Spare }).collect()
}

fn short_beyond(lodgings: &Lodgings, draining: &BTreeSet<Hosting>) -> BTreeMap<DeviceId, u64> {
    let mut short = lodgings.ledgers().short();
    for leaving in draining {
        let lacking = short.entry(leaving.device).or_insert(0);
        *lacking = lacking.saturating_sub(lodgings.bytes(*leaving));
    }
    short
}

fn own_making(lodgings: &Lodgings, device: DeviceId, lacking: u64) -> bool {
    let there =
        || lodgings.quarters().filter(|lodging| lodging.hosting.device == device).map(|lodging| lodging.quarters);
    let past_price = |quarters: &Quarters| {
        quarters
            .lodged()
            .size()
            .map_or(0, |size| quarters.weights.bytes(size).saturating_sub(quarters.weights.told(size)))
    };
    let loading = there().any(|quarters| matches!(quarters.lodged(), Lodged::Loading { .. }));
    loading || there().map(past_price).fold(0, u64::saturating_add) >= lacking
}

struct Leaver {
    class: u8,
    engaged: bool,
    owed_call: bool,
    load: f64,
    hosting: Hosting,
    bytes: u64,
}

fn leaver(situation: &Situation, lodging: QuartersAt<'_>) -> Option<Leaver> {
    let hosting = lodging.hosting;
    let Lodged::In { size } = lodging.quarters.lodged() else { return None };
    let footing = situation.footing(hosting, size)?;
    let run = situation
        .backlogs
        .get(&hosting.model)
        .map_or(0.0, |backlog| sift_core::num::real(backlog.units) * footing.each);
    let idle = situation.backlogs.get(&hosting.model).is_none_or(|backlog| backlog.units == 0);
    let class = if situation.pressing.contains(&hosting.model) {
        3
    } else if situation.wanted.contains(&hosting.model) {
        2
    } else {
        u8::from(!idle)
    };
    Some(Leaver {
        class,
        engaged: situation.engaged.contains(&hosting),
        owed_call: !idle && situation.untried.contains(&hosting),
        load: run / sift_core::num::real(footing.bytes.max(1)),
        hosting,
        bytes: footing.bytes,
    })
}

fn leavers(lodgings: &Lodgings, situation: &Situation) -> Vec<Leaver> {
    let mut ranked: Vec<Leaver> = lodgings.quarters().filter_map(|lodging| leaver(situation, lodging)).collect();
    ranked.sort_by(|one, other| {
        let order = one.class.cmp(&other.class).then(one.engaged.cmp(&other.engaged));
        order.then(one.load.total_cmp(&other.load)).then(one.hosting.cmp(&other.hosting))
    });
    ranked
}
