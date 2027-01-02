use std::collections::BTreeMap;
use std::time::Duration;

use sift_core::time::Moment;

use crate::hosting::{MOST_PRICES, ModelGroup};
use crate::hung::{Failing, LoadTurn, OpaqueStep, pause};
use crate::measure::Clocked;
use crate::situation::Footing;
use crate::weights::{FormWeights, StayEnd, StayRead, StayShown};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price {
    pub size: u32,
    pub bytes: u64,
    pub each: f64,
    pub built: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prices {
    pub group: ModelGroup,
    pub searched: bool,
    pub sizes: Vec<Price>,
    pub load: Duration,
    pub build: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lodged {
    Out,
    Loading { size: u32, since: Moment, began: Option<Moment>, place: u32 },
    In { size: u32 },
    Leaving { size: u32 },
}

impl Lodged {
    pub(crate) const fn moves(self) -> bool {
        matches!(self, Self::Loading { .. } | Self::Leaving { .. })
    }

    #[must_use]
    pub const fn size(self) -> Option<u32> {
        match self {
            Self::Out => None,
            Self::Loading { size, .. } | Self::In { size } | Self::Leaving { size } => Some(size),
        }
    }

    #[must_use]
    pub const fn staying(self) -> Option<u32> {
        match self {
            Self::Out | Self::Leaving { .. } => None,
            Self::Loading { size, .. } | Self::In { size } => Some(size),
        }
    }

    #[must_use]
    pub const fn begun(self, now: Moment) -> Self {
        match self {
            Self::Loading { size, since, began: None, place } => Self::Loading { size, since, began: Some(now), place },
            other @ (Self::Out | Self::Loading { .. } | Self::In { .. } | Self::Leaving { .. }) => other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Strait {
    pub(crate) missing: u64,
    pub(crate) beside: bool,
    pub(crate) lost_a_call: bool,
    pub(crate) shown: StayShown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Quarters {
    prices: Prices,
    lodged: Lodged,
    load: OpaqueStep,
    failing: Option<Failing>,
    clocks: BTreeMap<u32, Clocked>,
    unproven: Option<Moment>,
    pub(crate) weights: FormWeights,
    pub(crate) kept: bool,
    pub(crate) prepares: bool,
    pub(crate) free_before: Option<u64>,
    pub(crate) reading: StayRead,
    pub(crate) strait: Option<Strait>,
    pub(crate) stay_end: Option<StayEnd>,
}

fn told(prices: &Prices) -> BTreeMap<u32, u64> {
    prices.sizes.iter().rev().map(|price| (price.size, price.bytes)).collect()
}

fn loaded_in(quarters: &Quarters, price: &Price) -> Duration {
    quarters.load.usual().saturating_add(if price.built { Duration::ZERO } else { quarters.prices.build })
}

pub(crate) const fn turn_of(quarters: &Quarters) -> Option<LoadTurn> {
    let Lodged::Loading { since, began, place, .. } = quarters.lodged else { return None };
    Some(LoadTurn { unbegun: began.is_none(), since, place })
}

fn price_loading(quarters: &Quarters) -> Option<&Price> {
    let Lodged::Loading { size, .. } = quarters.lodged else { return None };
    quarters.prices.sizes.iter().find(|price| price.size == size)
}

pub(crate) fn usual_of(quarters: &Quarters) -> Duration {
    price_loading(quarters).map_or_else(|| quarters.load.usual(), |price| loaded_in(quarters, price))
}

pub(crate) fn build_of(quarters: &Quarters) -> Option<Duration> {
    price_loading(quarters).filter(|price| !price.built).map(|_| quarters.prices.build)
}

pub(crate) const fn of_search(quarters: &Quarters) -> bool {
    quarters.prices.searched
}

pub(crate) const fn group_of(quarters: &Quarters) -> ModelGroup {
    quarters.prices.group
}

pub(crate) const fn failing_of(quarters: &Quarters) -> Option<Failing> {
    quarters.failing
}

pub(crate) const fn unused(quarters: &Quarters) -> bool {
    matches!(quarters.lodged, Lodged::In { .. }) && quarters.unproven.is_some()
}

pub(crate) const fn prove(quarters: &mut Quarters) {
    quarters.unproven = None;
}

pub(crate) const fn put_off(quarters: &Quarters) -> bool {
    matches!(quarters.failing, Some(Failing { until: Some(_), .. }))
}

pub(crate) fn pause_over(quarters: &mut Quarters, now: Moment) -> bool {
    let paused = quarters.failing.as_mut().and_then(|failing| failing.until.take_if(|until| *until <= now));
    paused.is_some()
}

pub(crate) fn rate(quarters: &Quarters) -> Option<f64> {
    let measured = quarters.clocks.values().filter(|clock| clock.calls() > 0);
    measured.map(|clock| clock.unit_time().each).min_by(f64::total_cmp)
}

impl Quarters {
    #[must_use]
    pub fn priced(mut prices: Prices) -> Self {
        prices.sizes.truncate(MOST_PRICES);
        let mut weights = FormWeights::default();
        weights.list(told(&prices));
        let load = OpaqueStep::guessed(prices.load);
        let clocks = prices.sizes.iter().map(|price| (price.size, Clocked::guessed(price.each))).collect();
        Self {
            prices,
            lodged: Lodged::Out,
            load,
            failing: None,
            clocks,
            unproven: None,
            weights,
            kept: false,
            prepares: false,
            free_before: None,
            reading: StayRead::NotFitting,
            strait: None,
            stay_end: None,
        }
    }

    pub fn reprice(&mut self, mut prices: Prices) {
        prices.sizes.truncate(MOST_PRICES);
        let guessed =
            |price: &Price| self.clocks.get(&price.size).copied().unwrap_or_else(|| Clocked::guessed(price.each));
        self.clocks = prices.sizes.iter().map(|price| (price.size, guessed(price))).collect();
        self.weights.list(told(&prices));
        self.load.guess(prices.load);
        self.prices = prices;
    }

    #[must_use]
    pub const fn lodged(&self) -> Lodged {
        self.lodged
    }

    fn ready(&self, price: &Price, now: Moment) -> Duration {
        match self.lodged {
            Lodged::In { size } if size == price.size => Duration::ZERO,
            Lodged::Loading { size, since, .. } if size == price.size => {
                loaded_in(self, price).saturating_sub(now.since(since))
            }
            Lodged::Out | Lodged::Loading { .. } | Lodged::In { .. } | Lodged::Leaving { .. } => loaded_in(self, price),
        }
    }

    #[must_use]
    pub fn footings(&self, now: Moment) -> Vec<Footing> {
        let footing = |price: &Price| {
            let each = self.clocks.get(&price.size).map_or(price.each, |clock| clock.unit_time().each);
            Footing {
                size: price.size,
                bytes: self.weights.bytes(price.size),
                each,
                ready: self.ready(price, now),
                load: loaded_in(self, price),
            }
        };
        self.prices.sizes.iter().map(footing).collect()
    }

    pub const fn lodge(&mut self, lodged: Lodged) {
        self.lodged = lodged;
    }

    #[must_use]
    pub fn untried(&self, now: Moment) -> bool {
        match self.lodged {
            Lodged::Loading { .. } => true,
            Lodged::In { .. } => self.unproven.is_some_and(|landed| now.since(landed) <= self.load.usual()),
            Lodged::Out | Lodged::Leaving { .. } => false,
        }
    }

    pub fn settle(&mut self, now: Moment) -> Option<f64> {
        let Lodged::Loading { size, since, began, .. } = self.lodged else { return None };
        let (took, reckoned) = (now.since(began.unwrap_or(since)), self.load.usual());
        self.failing = None;
        self.lodged = Lodged::In { size };
        self.prices.sizes.iter_mut().filter(|price| price.size == size).for_each(|price| price.built = true);
        self.unproven = Some(now);
        if self.prepares {
            return None;
        }
        self.load.take(took);
        (!reckoned.is_zero()).then(|| took.as_secs_f64() / reckoned.as_secs_f64())
    }

    pub fn fail(&mut self, now: Moment) {
        let times = self.failing.map_or(1, |failing| failing.times.saturating_add(1));
        self.failing = Some(Failing { times, until: Some(now.after(pause(times))) });
    }

    pub fn clock(&mut self, units: u64, took: Duration) -> Option<f64> {
        let clock = self.clocks.get_mut(&self.lodged.size()?)?;
        let reckoned = clock.unit_time().each * sift_core::num::real(units);
        clock.take(units, took.as_secs_f64());
        self.unproven.take_if(|_| units > 0);
        (reckoned > 0.0).then(|| took.as_secs_f64() / reckoned)
    }
}
