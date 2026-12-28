use sift_core::num::real;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Observed {
    count: u64,
    sum: f64,
    squares: f64,
}

impl Observed {
    pub fn take(&mut self, value: f64) {
        self.count = self.count.saturating_add(1);
        self.sum += value;
        self.squares = value.mul_add(value, self.squares);
    }

    #[must_use]
    pub const fn count(&self) -> u64 {
        self.count
    }

    #[must_use]
    pub fn mean(&self) -> Option<f64> {
        (self.count > 0).then(|| self.sum / real(self.count))
    }

    #[must_use]
    pub fn spread(&self) -> f64 {
        if self.count < 2 {
            return f64::INFINITY;
        }
        let count = real(self.count);
        let apart = (self.sum / count).mul_add(-self.sum, self.squares).max(0.0);
        (apart / (count - 1.0)).sqrt()
    }

    #[must_use]
    pub fn doubt(&self) -> f64 {
        self.spread() / real(self.count).sqrt()
    }

    #[must_use]
    pub fn joined(self, other: Self) -> Self {
        Self {
            count: self.count.saturating_add(other.count),
            sum: self.sum + other.sum,
            squares: self.squares + other.squares,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measure {
    settled: Observed,
    fresh: Observed,
}

impl Measure {
    pub fn take(&mut self, value: f64) {
        self.fresh.take(value);
        if self.drifted() {
            self.settled = std::mem::take(&mut self.fresh);
        } else if self.fresh.count() >= self.settled.count() {
            self.settled = self.settled.joined(std::mem::take(&mut self.fresh));
        }
    }

    fn drifted(&self) -> bool {
        let (Some(old), Some(new)) = (self.settled.mean(), self.fresh.mean()) else { return false };
        (old - new).abs() > self.settled.doubt() + self.fresh.doubt()
    }

    #[must_use]
    pub fn whole(&self) -> Observed {
        self.settled.joined(self.fresh)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnitTime {
    pub each: f64,
    pub doubt: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clocked {
    guess: f64,
    seen: Measure,
}

impl Clocked {
    #[must_use]
    pub fn guessed(each: f64) -> Self {
        Self { guess: each, seen: Measure::default() }
    }

    pub fn take(&mut self, units: u64, seconds: f64) {
        if units > 0 {
            self.seen.take(seconds / real(units));
        }
    }

    #[must_use]
    pub fn unit_time(&self) -> UnitTime {
        let seen = self.seen.whole();
        seen.mean()
            .map_or(UnitTime { each: self.guess, doubt: f64::INFINITY }, |each| UnitTime { each, doubt: seen.doubt() })
    }

    #[must_use]
    pub fn calls(&self) -> u64 {
        self.seen.whole().count()
    }
}
