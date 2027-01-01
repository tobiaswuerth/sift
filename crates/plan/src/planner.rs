use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use sift_core::time::Moment;

use crate::backlog::Backlog;
use crate::demand::{SoughtModels, Stay, WorkDemand};
use crate::hosting::{DeviceId, Hosting, MOST_HOSTED, ModelId};
use crate::hung::{Failing, LoadNews, LoadTurn};
use crate::ledger::{FormRoom, most_together};
use crate::lodgings::{
    Carry, FormWanted, Lodgings, QuartersAt, Supply, held_on, offer, pauses_over, room_on, strained_on,
};
use crate::measure::Measure;
use crate::prices::{Lodged, Quarters, failing_of, put_off, rate, turn_of, unused, usual_of};
use crate::reckoning::{Directive, due};
use crate::shifts::replanned;
use crate::situation::{Footing, Situation, Standings};

pub const FIRST_MARGIN: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Happening {
    Waits { model: ModelId, backlog: Backlog },
    Sought { model: ModelId, stay: Duration },
    Unsought { model: ModelId },
    Load { hosting: Hosting, news: LoadNews },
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

fn quarters(planner: &Planner, hosting: Hosting) -> Option<&Quarters> {
    planner.lodgings.quarters().find(|lodging| lodging.hosting == hosting).map(|lodging| lodging.quarters)
}

#[must_use]
pub fn load_turn(planner: &Planner, hosting: Hosting) -> Option<LoadTurn> {
    quarters(planner, hosting).and_then(turn_of)
}

#[must_use]
pub fn free_before_load(planner: &Planner, hosting: Hosting) -> Option<u64> {
    quarters(planner, hosting)?.free_before
}

#[must_use]
pub fn load_usual(planner: &Planner, hosting: Hosting) -> Option<Duration> {
    quarters(planner, hosting).map(usual_of)
}

#[must_use]
pub fn load_began(planner: &Planner, hosting: Hosting) -> Option<Moment> {
    match quarters(planner, hosting)?.lodged() {
        Lodged::Loading { began, .. } => began,
        Lodged::Out | Lodged::In { .. } | Lodged::Leaving { .. } => None,
    }
}

#[must_use]
pub fn failing(planner: &Planner, hosting: Hosting) -> Option<Failing> {
    quarters(planner, hosting).and_then(failing_of)
}

fn outrun(lodgings: &Lodgings) -> BTreeSet<Hosting> {
    let on_processor = |card: Hosting| {
        let there = lodgings.quarters().find(|one| one.hosting.model == card.model && !one.hosting.on_card());
        there.and_then(|one| rate(one.quarters))
    };
    let slower = |card: &QuartersAt<'_>| {
        rate(card.quarters).zip(on_processor(card.hosting)).is_some_and(|(card, processor)| processor < card)
    };
    let cards = lodgings.quarters().filter(|one| one.hosting.on_card());
    cards.filter(slower).map(|one| one.hosting).collect()
}

fn margin(error: &Measure) -> f64 {
    let seen = error.whole();
    seen.mean().filter(|_| seen.count() > 1).map_or(FIRST_MARGIN, |mean| mean.abs() + seen.spread())
}

fn learn(error: &mut Measure, off: Option<f64>) {
    if let Some(ratio) = off {
        error.take(ratio - 1.0);
    }
}

fn reasoned(situation: &Situation, directives: Vec<Directive>) -> Vec<Reasoned> {
    let reason = |directive: &Directive| match directive {
        Directive::Load { hosting, .. } if situation.pressing.contains(&hosting.model) => Reason::Search,
        Directive::Load { .. } => Reason::Work,
        Directive::Unload { .. } => Reason::Room,
    };
    directives.into_iter().map(|directive| Reasoned { reason: reason(&directive), directive }).collect()
}

fn footings_at(lodgings: &Lodgings, lodging: &QuartersAt<'_>, now: Moment) -> Vec<Footing> {
    let most = lodgings.ledgers().devices.get(&lodging.hosting.device).map_or(u64::MAX, most_together);
    let mut footings = lodging.quarters.footings(now);
    for footing in footings.iter_mut().filter(|footing| footing.bytes < u64::MAX) {
        footing.bytes = footing.bytes.min(most);
    }
    footings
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
            Happening::Load { hosting, news } => return self.lodgings.hear_load(hosting, now, news),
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
        learn(&mut self.error, off);
    }

    #[must_use]
    pub fn situation(&self, now: Moment) -> Situation {
        let mut pressing = self.sought.unanswered(now);
        pressing.extend(self.demand.called());
        let untried = self.lodgings.quarters().filter(|lodging| lodging.quarters.untried(now));
        let unproven = self.lodgings.quarters().filter(|lodging| unused(lodging.quarters));
        let footings = |lodging: QuartersAt<'_>| (lodging.hosting, footings_at(&self.lodgings, &lodging, now));
        let open = self.lodgings.quarters().filter(|lodging| !put_off(lodging.quarters));
        let footings: BTreeMap<Hosting, Vec<Footing>> = open.map(footings).collect();
        let fits = |(hosting, forms): &(&Hosting, &Vec<Footing>)| {
            let form = |footing: &Footing| FormAt { hosting: **hosting, size: footing.size };
            forms.iter().any(|footing| form_room(self, form(footing), now) == FormRoom::Enough)
        };
        let fitting = footings.iter().filter(fits).map(|(hosting, _)| *hosting).collect();
        Situation {
            now,
            budgets: self.lodgings.ledgers().budgets(now, self.horizon),
            footings,
            loaded: self.lodgings.staying(),
            engaged: self.demand.engaged(),
            backlogs: self.demand.backlogs(),
            calls: self.demand.calls().clone(),
            wanted: self.sought.models(now),
            pressing,
            untried: untried.map(|lodging| lodging.hosting).collect(),
            unused: unproven.map(|lodging| lodging.hosting).collect(),
            outrun: outrun(&self.lodgings),
            fitting,
        }
    }

    #[must_use]
    pub const fn draining(&self) -> &BTreeSet<Hosting> {
        &self.draining
    }

    pub fn release(&mut self, hosting: Hosting, now: Moment) -> bool {
        self.lodgings.carry(Directive::Unload { hosting }, now) == Carry::Done
    }

    pub fn lapse(&mut self, now: Moment) -> bool {
        let paused = pauses_over(&mut self.lodgings, now);
        self.sought.lapse(now) || paused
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
        let asked = reasoned(&situation, due(&situation, &self.standings));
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
