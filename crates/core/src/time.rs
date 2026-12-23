use std::time::Duration;

pub const SECONDS_IN_MINUTE: u64 = 60;

#[must_use]
pub fn spanned(span: Duration) -> String {
    let seconds = span.as_secs();
    if seconds == 0 || span.subsec_millis() > 0 {
        format!("{} ms", span.as_millis())
    } else if seconds.is_multiple_of(SECONDS_IN_MINUTE) {
        format!("{} min", seconds.div_euclid(SECONDS_IN_MINUTE))
    } else {
        format!("{seconds} s")
    }
}

#[must_use]
pub fn millis(span: Duration) -> u64 {
    u64::try_from(span.as_millis()).unwrap_or(u64::MAX)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Moment(u64);

impl Moment {
    #[must_use]
    pub const fn at(nanos: u64) -> Self {
        Self(nanos)
    }

    #[must_use]
    pub const fn nanos(self) -> u64 {
        self.0
    }

    #[must_use]
    pub fn after(self, span: Duration) -> Self {
        Self(self.0.saturating_add(u64::try_from(span.as_nanos()).unwrap_or(u64::MAX)))
    }

    #[must_use]
    pub const fn since(self, earlier: Self) -> Duration {
        Duration::from_nanos(self.0.saturating_sub(earlier.0))
    }
}

pub trait Clock: Send + Sync {
    fn now(&self) -> Moment;

    fn rest(&self, span: Duration);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Deadline(Moment);

impl Deadline {
    #[must_use]
    pub fn within(clock: &dyn Clock, span: Duration) -> Self {
        Self(clock.now().after(span))
    }

    #[must_use]
    pub const fn never() -> Self {
        Self(Moment::at(u64::MAX))
    }

    #[must_use]
    pub fn passed(self, clock: &dyn Clock) -> bool {
        clock.now() >= self.0
    }

    #[must_use]
    pub fn left(self, clock: &dyn Clock) -> Duration {
        self.0.since(clock.now())
    }
}
