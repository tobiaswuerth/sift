use crate::measure::Measure;

pub const MOST_CALL_SIZES: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Above,
    Below,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum SizeTrial {
    Asked(Side),
    Landed { side: Side, each: f64 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct SizePair {
    credit: f64,
    gains: Measure,
}

impl SizePair {
    fn hope(&self) -> f64 {
        let seen = self.gains.whole();
        seen.mean().map_or(1.0, |gain| (gain + seen.doubt()).clamp(0.0, 1.0))
    }

    fn proven(&self) -> bool {
        let seen = self.gains.whole();
        seen.mean().is_some_and(|gain| gain > seen.doubt())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct SizePairs {
    above: SizePair,
    below: SizePair,
}

impl SizePairs {
    const fn side(&mut self, side: Side) -> &mut SizePair {
        match side {
            Side::Above => &mut self.above,
            Side::Below => &mut self.below,
        }
    }

    fn ripen(&mut self) {
        self.above.credit += self.above.hope();
        self.below.credit += self.below.hope();
    }

    fn due(&self, open: impl Fn(Side) -> bool) -> Option<Side> {
        let ripe = |side: Side, pair: &SizePair| pair.credit >= 1.0 && open(side);
        match (ripe(Side::Above, &self.above), ripe(Side::Below, &self.below)) {
            (true, true) if self.below.credit > self.above.credit => Some(Side::Below),
            (true, _) => Some(Side::Above),
            (false, true) => Some(Side::Below),
            (false, false) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CallSizes {
    ladder: Vec<u64>,
    at: usize,
    asked: u64,
    pairs: SizePairs,
    trial: Option<SizeTrial>,
}

impl CallSizes {
    #[must_use]
    pub fn new(mut ladder: Vec<u64>) -> Self {
        ladder.sort_unstable();
        ladder.dedup();
        ladder.truncate(MOST_CALL_SIZES);
        let asked = ladder.first().copied().unwrap_or(1);
        Self { ladder, at: 0, asked, pairs: SizePairs::default(), trial: None }
    }

    #[must_use]
    pub fn present(&self) -> u64 {
        self.ladder.get(self.at).copied().unwrap_or(1)
    }

    #[must_use]
    pub const fn asked(&self) -> u64 {
        self.asked
    }

    fn beside(&self, side: Side) -> Option<usize> {
        match side {
            Side::Above => self.at.checked_add(1).filter(|place| *place < self.ladder.len()),
            Side::Below => self.at.checked_sub(1),
        }
    }

    fn class(&self, units: u64) -> usize {
        self.ladder.partition_point(|size| *size < units).min(self.ladder.len().saturating_sub(1))
    }

    pub fn choose(&mut self) -> u64 {
        let tried = match self.trial {
            Some(SizeTrial::Asked(side)) => Some(side),
            Some(SizeTrial::Landed { .. }) => None,
            None => {
                let due = self.pairs.due(|side| self.beside(side).is_some());
                match due {
                    Some(side) => {
                        self.pairs.side(side).credit = 0.0;
                        self.trial = Some(SizeTrial::Asked(side));
                    }
                    None => self.pairs.ripen(),
                }
                due
            }
        };
        let beside = tried.and_then(|side| self.beside(side)).and_then(|place| self.ladder.get(place)).copied();
        self.asked = beside.unwrap_or_else(|| self.present());
        self.asked
    }

    pub fn take(&mut self, units: u64, each: f64) {
        let class = self.class(units);
        match self.trial {
            Some(SizeTrial::Asked(side)) if self.beside(side) == Some(class) => {
                self.trial = Some(SizeTrial::Landed { side, each });
            }
            Some(SizeTrial::Landed { side, each: tried }) if class == self.at => {
                self.trial = None;
                self.pair(side, tried, each);
            }
            Some(SizeTrial::Asked(_) | SizeTrial::Landed { .. }) | None => {}
        }
    }

    fn pair(&mut self, side: Side, tried: f64, each: f64) {
        if each <= 0.0 {
            return;
        }
        self.pairs.side(side).gains.take((each - tried) / each);
        if let Some(place) = self.beside(side).filter(|_| self.pairs.side(side).proven()) {
            self.at = place;
            self.pairs = SizePairs::default();
        }
    }
}
