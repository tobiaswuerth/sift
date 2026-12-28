use std::collections::BTreeMap;
use std::time::Duration;

use sift_core::time::Moment;

use crate::hosting::{MOST_PRICES, ModelGroup};
use crate::hung::OpaqueStep;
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
    Loading { size: u32, since: Moment },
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
    clocks: BTreeMap<u32, Clocked>,
    unproven: Option<Moment>,
    pub(crate) weights: FormWeights,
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
            clocks,
            unproven: None,
            weights,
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
            Lodged::Loading { size, since } if size == price.size => self.load.usual().saturating_sub(now.since(since)),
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

    #[must_use]
    pub fn overdue(&self, now: Moment) -> bool {
        matches!(self.lodged, Lodged::Loading { since, .. } if self.load.overdue(since, now))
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
        let Lodged::Loading { size, since } = self.lodged else { return None };
        let (took, reckoned) = (now.since(since), self.load.usual());
        self.load.take(took);
        self.lodged = Lodged::In { size };
        self.unproven = Some(now);
        (!reckoned.is_zero()).then(|| took.as_secs_f64() / reckoned.as_secs_f64())
    }

    pub fn clock(&mut self, units: u64, took: Duration) -> Option<f64> {
        let clock = self.clocks.get_mut(&self.lodged.size()?)?;
        let reckoned = clock.unit_time().each * sift_core::num::real(units);
        clock.take(units, took.as_secs_f64());
        self.unproven.take_if(|_| units > 0);
        (reckoned > 0.0).then(|| took.as_secs_f64() / reckoned)
    }
}
