use crate::hosting::{Hosting, ModelId};
use crate::reckoning::{Reckoned, reckoned};
use crate::situation::{Situation, Standings};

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
    new.mul_add(margin, new) < old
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
    let later = new.answered > old.answered || new.end > old.end;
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

fn other_sizes(situation: &Situation, standings: &Standings) -> Vec<Stood> {
    let sized = |(hosting, footings): (&Hosting, &Vec<crate::situation::Footing>)| {
        let stood = standings.sized(*hosting);
        let sizes = footings.iter().map(|footing| footing.size).filter(move |size| stood != Some(*size));
        sizes.map(|size| Stood { hosting: *hosting, size }).collect::<Vec<_>>()
    };
    situation.footings.iter().flat_map(sized).collect()
}

fn shifts(situation: &Situation, standings: &Standings) -> Vec<Shift> {
    let others = other_sizes(situation, standings);
    let mut found: Vec<Shift> = standings.hostings().map(Shift::Leave).collect();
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
}

struct Considered {
    shift: Shift,
    standings: Standings,
    reckoned: Reckoned,
}

fn kept_to_cards(situation: &Situation, standings: &Standings) -> Standings {
    let place = |card: &Hosting| card.on_card() && !situation.outrun.contains(card) && situation.takes(*card);
    let has_card = |model: ModelId| situation.footings.keys().any(|hosting| hosting.model == model && place(hosting));
    let beside = standings.hostings().filter(|hosting| !hosting.on_card() && has_card(hosting.model));
    beside.fold(standings.clone(), |kept, hosting| kept.without(hosting))
}

fn steadied(situation: &Situation, standings: Standings) -> Standings {
    let pressing = situation.loaded.iter().filter(|(hosting, _)| situation.pressing.contains(&hosting.model));
    let steady = pressing.fold(
        standings,
        |steady, (hosting, size)| {
            if steady.stands(*hosting) { steady.with(*hosting, *size) } else { steady }
        },
    );
    kept_to_cards(situation, &steady)
}

fn best_shift(situation: &Situation, held: &Replanned, margin: f64) -> Option<Considered> {
    let mut chosen: Option<Considered> = None;
    for shift in shifts(situation, &held.standings) {
        let standings = steadied(situation, shift.made(&held.standings));
        if standings == held.standings {
            continue;
        }
        let tried = Considered { shift, reckoned: reckoned(situation, &standings), standings };
        let leads = chosen.as_ref().is_none_or(|leading| sooner(&tried.reckoned, &leading.reckoned, 0.0));
        if leads && sooner(&tried.reckoned, &held.reckoned, margin) {
            chosen = Some(tried);
        }
    }
    chosen
}

#[must_use]
pub fn replanned(situation: &Situation, standings: &Standings, margin: f64) -> Replanned {
    let steady = steadied(situation, standings.clone());
    let mut held = Replanned { reckoned: reckoned(situation, &steady), standings: steady, shifts: Vec::new() };
    for _ in 0..MOST_SHIFTS {
        let Some(tried) = best_shift(situation, &held, margin) else { break };
        held.shifts.push(tried.shift);
        (held.standings, held.reckoned) = (tried.standings, tried.reckoned);
    }
    held
}
