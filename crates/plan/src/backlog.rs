use sift_core::num::real;
use sift_core::time::Moment;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Backlog {
    pub units: u64,
    pub searches: u64,
    pub worth: f64,
    pub head: f64,
    pub since: Moment,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Owed {
    pub units: f64,
    pub worth: f64,
    pub head: f64,
    pub waited: f64,
}

impl Backlog {
    #[must_use]
    pub fn owed(&self, left: f64, now: Moment) -> Owed {
        let share = if self.units == 0 { 0.0 } else { (left / real(self.units)).clamp(0.0, 1.0) };
        Owed { units: left, worth: self.worth * share, head: self.head, waited: now.since(self.since).as_secs_f64() }
    }
}

impl Owed {
    #[must_use]
    pub fn index(&self, each: f64, load: f64) -> f64 {
        let need = self.units.mul_add(each, load);
        if self.units <= 0.0 || need <= 0.0 || each <= 0.0 {
            return 0.0;
        }
        let rate = if load > 0.0 { self.worth / need } else { self.head / each };
        rate * (1.0 + self.waited / need)
    }
}
