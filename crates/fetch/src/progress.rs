use std::io::Write;
use std::time::Duration;

use sift_core::time::{Clock, Moment};

pub const TOLD_EVERY: Duration = Duration::from_secs(1);
const NANOS_PER_SECOND: u128 = 1_000_000_000;
const MEBIBYTE: u64 = 1 << 20;
const TENTHS: u64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arrived<'a> {
    pub file: &'a str,
    pub held: u64,
    pub length: u64,
    pub rate: u64,
    pub whole: bool,
}

pub trait Onlooker {
    fn tell(&mut self, step: &Arrived<'_>);
}

pub struct Silent;

impl Onlooker for Silent {
    fn tell(&mut self, _step: &Arrived<'_>) {}
}

pub(crate) struct Rate {
    began: Moment,
    told: Moment,
    arrived: u64,
}

impl Rate {
    pub(crate) fn begin(clock: &dyn Clock) -> Self {
        let now = clock.now();
        Self { began: now, told: now, arrived: 0 }
    }

    pub(crate) fn rate(&mut self, clock: &dyn Clock, arrived: u64) -> Option<u64> {
        self.arrived = self.arrived.saturating_add(arrived);
        let now = clock.now();
        if now.since(self.told) < TOLD_EVERY {
            return None;
        }
        self.told = now;
        Some(self.rated(now))
    }

    pub(crate) fn rated(&self, now: Moment) -> u64 {
        let nanos = now.since(self.began).as_nanos().max(1);
        let rate = u128::from(self.arrived).saturating_mul(NANOS_PER_SECOND).checked_div(nanos);
        rate.map_or(u64::MAX, |rate| u64::try_from(rate).unwrap_or(u64::MAX))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Terminal,
    Pipe,
}

pub struct ProgressLines<W: Write> {
    to: W,
    screen: Screen,
}

fn mebibytes(bytes: u64) -> String {
    let tenth = (bytes % MEBIBYTE).saturating_mul(TENTHS) / MEBIBYTE;
    format!("{}.{tenth}", bytes / MEBIBYTE)
}

impl<W: Write> ProgressLines<W> {
    pub const fn new(to: W, screen: Screen) -> Self {
        Self { to, screen }
    }
}

impl<W: Write> Onlooker for ProgressLines<W> {
    fn tell(&mut self, step: &Arrived<'_>) {
        let Arrived { file, held, length, rate, whole } = *step;
        let said = format!("{file}: {} of {} MiB, {} MiB/s", mebibytes(held), mebibytes(length), mebibytes(rate));
        let written = match self.screen {
            Screen::Terminal if whole => writeln!(self.to, "\r{said}"),
            Screen::Terminal => write!(self.to, "\r{said}"),
            Screen::Pipe => writeln!(self.to, "{said}"),
        };
        written.and_then(|()| self.to.flush()).unwrap_or_default();
    }
}
