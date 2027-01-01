use std::collections::{BTreeMap, BTreeSet};

use crate::hosting::{DeviceId, Hosting, ModelId};
use crate::situation::{Footing, Situation, Standings, roomiest};
use crate::undone::{DONE, Undone, call_of, stranded, unserved};

pub const MOST_RECKONED_STEPS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Directive {
    Load { hosting: Hosting, size: u32 },
    Unload { hosting: Hosting },
}

impl Directive {
    #[must_use]
    pub const fn hosting(self) -> Hosting {
        match self {
            Self::Load { hosting, .. } | Self::Unload { hosting } => hosting,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reckoned {
    pub unplaced: u32,
    pub answered: f64,
    pub stranded: f64,
    pub end: f64,
    pub unserved: BTreeSet<ModelId>,
    pub displaced: u32,
    pub loads: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Lodger {
    footing: Footing,
    ready_at: f64,
    owed_call: bool,
    unused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Applicant {
    hosting: Hosting,
    lodger: Lodger,
    worth: f64,
}

struct Reckoning<'a> {
    situation: &'a Situation,
    standings: &'a Standings,
    time: f64,
    undone: Undone<'a>,
    lodgers: BTreeMap<Hosting, Lodger>,
    directed: Vec<Directive>,
}

impl<'a> Reckoning<'a> {
    fn begin(situation: &'a Situation, standings: &'a Standings) -> Self {
        let lodged = |(hosting, size): (&Hosting, &u32)| {
            let footing = situation.footing(*hosting, *size)?;
            let (owed_call, unused) = (situation.untried.contains(hosting), situation.unused.contains(hosting));
            Some((*hosting, Lodger { footing, ready_at: footing.ready.as_secs_f64(), owed_call, unused }))
        };
        let lodgers = situation.loaded.iter().filter_map(lodged).collect();
        Self { situation, standings, time: 0.0, undone: Undone::begin(situation), lodgers, directed: Vec::new() }
    }

    fn ready(&self, lodger: &Lodger) -> bool {
        lodger.ready_at <= self.time + DONE
    }

    fn answering(&self, model: ModelId) -> Option<Hosting> {
        let units = self.undone.first_units(model);
        let answers = |lodger: &Lodger| units.mul_add(lodger.footing.each, lodger.ready_at.max(self.time));
        let held =
            self.lodgers.iter().filter(|(hosting, _)| hosting.model == model && self.standings.stands(**hosting));
        held.min_by(|one, other| answers(one.1).total_cmp(&answers(other.1))).map(|(hosting, _)| *hosting)
    }

    fn worth(&self, hosting: Hosting, lodger: &Lodger) -> f64 {
        let first = || self.answering(hosting.model).is_none_or(|held| held == hosting);
        if self.undone.pressing(hosting.model) && first() {
            return if self.undone.calling(hosting.model) { f64::INFINITY } else { f64::MAX };
        }
        let load = (lodger.ready_at - self.time).max(0.0);
        self.undone.owed(hosting.model, self.time).map_or(0.0, |owed| owed.index(lodger.footing.each, load))
    }

    fn cleared(&self, applicant: &Applicant) -> Option<Vec<Hosting>> {
        let Applicant { hosting, lodger, .. } = *applicant;
        let most = self.situation.budget(hosting.device).checked_sub(lodger.footing.bytes)?;
        let bytes = |other: &Hosting| self.lodgers.get(other).map_or(0, |held| held.footing.bytes);
        let mut used = used(self, hosting.device).saturating_sub(bytes(&hosting));
        let mut gone = Vec::new();
        for other in leavers(self, applicant) {
            if used <= most {
                break;
            }
            used = used.saturating_sub(bytes(&other));
            gone.push(other);
        }
        for spared in gone.clone().into_iter().rev() {
            if used.saturating_add(bytes(&spared)) <= most {
                used = used.saturating_add(bytes(&spared));
                gone.retain(|other| *other != spared);
            }
        }
        (used <= most).then_some(gone)
    }

    fn admit(&mut self, applicant: &Applicant) {
        let Applicant { hosting, lodger, .. } = *applicant;
        let stale = self.lodgers.contains_key(&hosting);
        let unused = self.lodgers.get(&hosting).is_some_and(|lying| lying.unused);
        if unused || (stale && !movable(self, hosting, applicant)) {
            return;
        }
        let Some(gone) = self.cleared(applicant) else { return };
        for other in stale.then_some(hosting).into_iter().chain(gone) {
            self.lodgers.remove(&other);
            self.directed.push(Directive::Unload { hosting: other });
        }
        self.lodgers.insert(hosting, lodger);
        self.directed.push(Directive::Load { hosting, size: lodger.footing.size });
    }

    fn settle(&mut self) {
        let mut open: Vec<Hosting> = self.standings.hostings().collect();
        while let Some(applicant) = foremost(self, &open) {
            open.retain(|hosting| *hosting != applicant.hosting);
            self.admit(&applicant);
        }
    }

    fn serving(&self) -> Vec<Hosting> {
        let mut serving: Vec<Hosting> = Vec::new();
        let mut taken: BTreeMap<ModelId, u64> = BTreeMap::new();
        let devices: BTreeSet<DeviceId> = self.lodgers.keys().map(|hosting| hosting.device).collect();
        for device in devices {
            let beside = |model: ModelId| taken.get(&model).copied().unwrap_or(0);
            let open = self.lodgers.iter().filter(|(hosting, _)| {
                hosting.device == device
                    && (hosting.on_card() || self.standings.stands(**hosting))
                    && self.undone.outlasts(hosting.model, beside(hosting.model))
            });
            let ranked = open.map(|(hosting, lodger)| (self.worth(*hosting, lodger), *hosting, lodger));
            let due = ranked.filter(|(worth, _, lodger)| self.ready(lodger) || worth.is_infinite());
            let best = due.max_by(|one, other| one.0.total_cmp(&other.0).then(other.1.cmp(&one.1)));
            let Some((_, hosting, lodger)) = best.filter(|(_, _, lodger)| self.ready(lodger)) else { continue };
            let call = call_of(self.situation, hosting.model, lodger.footing.size);
            taken.entry(hosting.model).and_modify(|units| *units = units.saturating_add(call)).or_insert(call);
            serving.push(hosting);
        }
        serving
    }

    fn advance(&mut self) -> bool {
        let mut rates: BTreeMap<ModelId, f64> = BTreeMap::new();
        let serving = self.serving();
        for (hosting, lodger) in self.lodgers.iter_mut().filter(|(hosting, _)| serving.contains(hosting)) {
            (lodger.owed_call, lodger.unused) = (false, false);
            *rates.entry(hosting.model).or_insert(0.0) += lodger.footing.each.recip();
        }
        let loaded = self.lodgers.values().map(|lodger| lodger.ready_at - self.time).filter(|wait| *wait > DONE);
        let steps = self.undone.soonest(&rates).into_iter().chain(loaded);
        let Some(step) = steps.filter(|step| step.is_finite()).min_by(f64::total_cmp) else { return false };
        self.time += step;
        self.undone.work(&rates, step, self.time);
        true
    }
}

fn used(run: &Reckoning<'_>, device: DeviceId) -> u64 {
    let on = run.lodgers.iter().filter(|(hosting, _)| hosting.device == device);
    on.fold(0, |bytes, (_, lodger)| bytes.saturating_add(lodger.footing.bytes))
}

fn movable(run: &Reckoning<'_>, hosting: Hosting, applicant: &Applicant) -> bool {
    let Some(lodger) = run.lodgers.get(&hosting) else { return false };
    let spent = !lodger.owed_call || !run.undone.waits(hosting.model) || applicant.worth >= f64::MAX;
    run.ready(lodger) && spent
}

fn kept(run: &Reckoning<'_>, hosting: Hosting, applicant: &Applicant) -> bool {
    if applicant.worth >= f64::MAX || !run.situation.wanted.contains(&hosting.model) {
        return false;
    }
    let copies = run.lodgers.iter().filter(|(other, copy)| other.model == hosting.model && run.ready(copy));
    roomiest(&run.situation.budgets, copies.map(|(other, _)| *other)) == Some(hosting)
}

struct Leaving {
    wanted: bool,
    worth: f64,
    hosting: Hosting,
}

fn leavers(run: &Reckoning<'_>, applicant: &Applicant) -> Vec<Hosting> {
    let beside = run.lodgers.iter().filter(|(hosting, _)| {
        **hosting != applicant.hosting
            && hosting.device == applicant.hosting.device
            && movable(run, **hosting, applicant)
            && !kept(run, **hosting, applicant)
    });
    let ranked = beside.map(|(hosting, lodger)| {
        let worth = if run.standings.stands(*hosting) { run.worth(*hosting, lodger) } else { -1.0 };
        Leaving { wanted: run.situation.wanted.contains(&hosting.model), worth, hosting: *hosting }
    });
    let mut leaving: Vec<Leaving> = ranked.filter(|one| one.worth < applicant.worth).collect();
    leaving.sort_by(|one, other| {
        let order = one.wanted.cmp(&other.wanted).then(one.worth.total_cmp(&other.worth));
        order.then(one.hosting.cmp(&other.hosting))
    });
    leaving.into_iter().map(|one| one.hosting).collect()
}

fn searched(run: &Reckoning<'_>, device: DeviceId) -> bool {
    let calling = |model: &ModelId| run.undone.calling(*model);
    run.situation
        .pressing
        .iter()
        .filter(|model| calling(model))
        .any(|model| run.answering(*model).is_some_and(|hosting| hosting.device == device))
}

fn applying(run: &Reckoning<'_>, hosting: Hosting) -> Option<Applicant> {
    let size = run.standings.sized(hosting)?;
    let settled = run.lodgers.get(&hosting).is_some_and(|lodger| lodger.footing.size == size);
    let called = run.undone.pressing(hosting.model) && run.answering(hosting.model).is_none();
    let asks = called || (run.undone.waits(hosting.model) && !searched(run, hosting.device));
    if settled || !asks {
        return None;
    }
    let footing = run.situation.footing(hosting, size)?;
    let lodger = Lodger { footing, ready_at: run.time + footing.load.as_secs_f64(), owed_call: false, unused: false };
    Some(Applicant { hosting, lodger, worth: run.worth(hosting, &lodger) })
}

fn foremost(run: &Reckoning<'_>, open: &[Hosting]) -> Option<Applicant> {
    let applicants = open.iter().filter_map(|hosting| applying(run, *hosting));
    applicants.max_by(|one, other| one.worth.total_cmp(&other.worth).then(other.hosting.cmp(&one.hosting)))
}

fn answer(run: &Reckoning<'_>, model: ModelId) -> Option<f64> {
    let standing = || {
        let lodger = run.lodgers.get(&run.answering(model)?).filter(|_| !run.undone.calling(model))?;
        Some(lodger.ready_at + lodger.footing.each)
    };
    run.undone.answer(model).or_else(standing)
}

fn displaced(run: &Reckoning<'_>) -> usize {
    let lodged = |hostings: Vec<&Hosting>, model: ModelId| hostings.iter().any(|hosting| hosting.model == model);
    let kept = run.situation.wanted.difference(&run.situation.pressing);
    let held = kept.filter(|model| lodged(run.situation.loaded.keys().collect(), **model));
    held.filter(|model| !lodged(run.lodgers.keys().collect(), **model)).count()
}

fn counted(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

#[must_use]
pub fn reckoned(situation: &Situation, standings: &Standings) -> Reckoned {
    let mut run = Reckoning::begin(situation, standings);
    run.settle();
    for _ in 0..MOST_RECKONED_STEPS {
        if !run.advance() {
            break;
        }
        run.settle();
    }
    let answers: Vec<f64> = situation.pressing.iter().filter_map(|model| answer(&run, *model)).collect();
    Reckoned {
        unplaced: counted(situation.pressing.len().saturating_sub(answers.len())),
        answered: answers.iter().sum(),
        stranded: stranded(&run.undone),
        end: run.time,
        unserved: unserved(&run.undone),
        displaced: counted(displaced(&run)),
        loads: counted(run.directed.iter().filter(|one| matches!(one, Directive::Load { .. })).count()),
    }
}

#[must_use]
pub fn due(situation: &Situation, standings: &Standings) -> Vec<Directive> {
    let mut run = Reckoning::begin(situation, standings);
    run.settle();
    run.directed
}
