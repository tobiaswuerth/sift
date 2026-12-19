use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Busy,
    Ready,
    Starved,
    Blocked,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub units: u64,
    pub work: Duration,
    pub busy: Duration,
    pub ready: Duration,
    pub starved: Duration,
    pub blocked: Duration,
}

impl Tally {
    pub(crate) const fn credit(&mut self, units: u64, spent: Duration) {
        self.units = self.units.saturating_add(units);
        self.work = self.work.saturating_add(spent);
    }

    pub(crate) const fn spend(&mut self, phase: Phase, spent: Duration) {
        let total = match phase {
            Phase::Busy => &mut self.busy,
            Phase::Ready => &mut self.ready,
            Phase::Starved => &mut self.starved,
            Phase::Blocked => &mut self.blocked,
        };
        *total = total.saturating_add(spent);
    }
}
