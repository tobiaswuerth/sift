use std::collections::BTreeSet;

use crate::hosting::{DeviceId, Hosting, ModelId};
use crate::reckoning::{Reckoned, reckoned};
use crate::situation::{Footing, Situation, Standings};
use crate::undone::DONE;

pub const MOST_SHIFTS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stood {
    pub hosting: Hosting,
    pub size: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shift {
    Stand(Stood),
    Leave(Hosting),
    Carry { from: Hosting, to: Stood },
    Squeeze { stand: Stood, beside: Stood },
}

impl Shift {
    fn made(self, standings: &Standings) -> Standings {
        match self {
            Self::Stand(stood) => standings.with(stood.hosting, stood.size),
            Self::Leave(hosting) => standings.without(hosting),
            Self::Carry { from, to } => standings.without(from).with(to.hosting, to.size),
            Self::Squeeze { stand, beside } => {
                standings.with(stand.hosting, stand.size).with(beside.hosting, beside.size)
            }
        }
    }
}

fn beyond(new: f64, old: f64, margin: f64) -> bool {
    new.mul_add(margin, new) + DONE < old
}

fn decided(tried: f64, held: f64, margin: f64) -> Option<bool> {
    let better = beyond(tried, held, margin);
    (better || beyond(held, tried, margin)).then_some(better)
}

fn serving_more(new: &Reckoned, old: &Reckoned) -> Option<bool> {
    let fewer = new.unserved.is_subset(&old.unserved);
    (new.unserved != old.unserved && (fewer || old.unserved.is_subset(&new.unserved))).then_some(fewer)
}

fn sparing(new: &Reckoned, old: &Reckoned) -> bool {
    let later = beyond(old.answered, new.answered, 0.0) || beyond(old.end, new.end, 0.0);
    new.displaced < old.displaced || (new.displaced == old.displaced && new.loads < old.loads && !later)
}

fn sooner(new: &Reckoned, old: &Reckoned, margin: f64) -> bool {
    if new.unplaced != old.unplaced {
        return new.unplaced < old.unplaced;
    }
    let later = || decided(new.stranded, old.stranded, margin).or_else(|| decided(new.end, old.end, margin));
    let judged = decided(new.answered, old.answered, margin).or_else(|| serving_more(new, old)).or_else(later);
    judged.unwrap_or_else(|| sparing(new, old))
}

fn alike(situation: &Situation, one: DeviceId, other: DeviceId) -> bool {
    let priced = |device: DeviceId| {
        let there = situation.footings.iter().filter(move |(hosting, _)| hosting.device == device);
        there.filter(|(hosting, _)| situation.has_use_of(hosting.model)).map(|(hosting, sizes)| (hosting.model, sizes))
    };
    situation.budget(one) == situation.budget(other) && priced(one).eq(priced(other))
}

fn repeated(situation: &Situation, standings: &Standings) -> BTreeSet<DeviceId> {
    let held = standings.hostings().chain(situation.loaded.keys().copied());
    let taken: BTreeSet<DeviceId> = held.map(|hosting| hosting.device).collect();
    let mut first: Vec<DeviceId> = Vec::new();
    let mut repeated = BTreeSet::new();
    for device in situation.budgets.keys().copied().filter(|device| !taken.contains(device)) {
        if first.iter().any(|before| alike(situation, *before, device)) {
            repeated.insert(device);
        } else {
            first.push(device);
        }
    }
    repeated
}

fn other_sizes(situation: &Situation, standings: &Standings) -> Vec<Stood> {
    let repeated = repeated(situation, standings);
    let sized = |(hosting, footings): (&Hosting, &Vec<Footing>)| {
        let stood = standings.sized(*hosting);
        let sizes = footings.iter().map(|footing| footing.size).filter(move |size| stood != Some(*size));
        sizes.map(|size| Stood { hosting: *hosting, size }).collect::<Vec<_>>()
    };
    let useful = |(hosting, _): &(&Hosting, &Vec<Footing>)| {
        situation.has_use_of(hosting.model) && !repeated.contains(&hosting.device)
    };
    situation.footings.iter().filter(useful).flat_map(sized).collect()
}

fn shifts(situation: &Situation, standings: &Standings) -> Vec<Shift> {
    let others = other_sizes(situation, standings);
    let useful = standings.hostings().filter(|hosting| situation.has_use_of(hosting.model));
    let mut found: Vec<Shift> = useful.map(Shift::Leave).collect();
    for stand in &others {
        found.push(Shift::Stand(*stand));
        let fresh = standings.sized(stand.hosting).is_none();
        let elsewhere = standings.hostings().filter(|from| from.model == stand.hosting.model && fresh);
        found.extend(elsewhere.map(|from| Shift::Carry { from, to: *stand }));
        let resized = others.iter().filter(|beside| {
            beside.hosting != stand.hosting
                && beside.hosting.device == stand.hosting.device
                && standings.sized(beside.hosting).is_some()
        });
        found.extend(resized.filter(|_| fresh).map(|beside| Shift::Squeeze { stand: *stand, beside: *beside }));
    }
    found
}

#[derive(Clone, Debug, PartialEq)]
pub struct Replanned {
    pub standings: Standings,
    pub shifts: Vec<Shift>,
    pub reckoned: Reckoned,
    pub tried: usize,
}

struct Considered {
    shift: Shift,
    standings: Standings,
    reckoned: Reckoned,
}

fn kept_to_cards(situation: &Situation, standings: &Standings) -> Standings {
    let has_card = |model: ModelId| {
        let mut places = situation.footings.keys().filter(|hosting| hosting.model == model);
        places.any(|hosting| situation.card_takes(*hosting))
    };
    let beside = standings.hostings().filter(|hosting| !hosting.on_card() && has_card(hosting.model));
    beside.fold(standings.clone(), |kept, hosting| kept.without(hosting))
}

fn steadied(situation: &Situation, standings: Standings) -> Standings {
    let searched = |model: &ModelId| situation.pressing.contains(model) || situation.wanted.contains(model);
    let lying = situation.loaded.iter().filter(|(hosting, _)| searched(&hosting.model));
    let steady = lying.fold(
        standings,
        |steady, (hosting, size)| {
            if steady.stands(*hosting) { steady.with(*hosting, *size) } else { steady }
        },
    );
    kept_to_cards(situation, &steady)
}

fn best_shift(situation: &Situation, held: &mut Replanned, margin: f64) -> Option<Considered> {
    let mut chosen: Option<Considered> = None;
    for shift in shifts(situation, &held.standings) {
        let standings = steadied(situation, shift.made(&held.standings));
        if standings == held.standings {
            continue;
        }
        held.tried = held.tried.saturating_add(1);
        let tried = Considered { shift, reckoned: reckoned(situation, &standings), standings };
        let leads = chosen.as_ref().is_none_or(|leading| sooner(&tried.reckoned, &leading.reckoned, 0.0));
        if leads && sooner(&tried.reckoned, &held.reckoned, margin) {
            chosen = Some(tried);
        }
    }
    chosen
}

fn with_those_lying(situation: &Situation, standings: &Standings) -> Standings {
    let lying = situation.loaded.iter().filter(|(hosting, _)| situation.has_use_of(hosting.model));
    let unnamed = lying.filter(|(hosting, _)| !standings.stands(**hosting));
    unnamed.fold(standings.clone(), |all, (hosting, size)| all.with(*hosting, *size))
}

#[must_use]
pub fn replanned(situation: &Situation, standings: &Standings, margin: f64) -> Replanned {
    let steady = steadied(situation, with_those_lying(situation, standings));
    let mut held =
        Replanned { reckoned: reckoned(situation, &steady), standings: steady, shifts: Vec::new(), tried: 1 };
    for _ in 0..MOST_SHIFTS {
        let Some(tried) = best_shift(situation, &mut held, margin) else { break };
        held.shifts.push(tried.shift);
        (held.standings, held.reckoned) = (tried.standings, tried.reckoned);
    }
    held
}
