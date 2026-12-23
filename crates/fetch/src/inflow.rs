use std::io::{self, Read};
use std::time::Duration;

use sift_core::num::{far, wide};
use sift_core::time::{Clock, Deadline};
use sift_store::failure::Failure;

const BODY_PIECE: usize = 64 << 10;
const LEAST_A_SECOND: u64 = 2 << 10;

pub(crate) enum BodyEnd {
    Early,
    Cut(String),
    Stalled,
    Slow,
    Overlong,
}

pub(crate) const fn least_in(patience: Duration) -> u64 {
    LEAST_A_SECOND.saturating_mul(patience.as_secs())
}

pub(crate) struct Inflow<'a> {
    body: Box<dyn Read + Send>,
    clock: &'a dyn Clock,
    patience: Duration,
    span: Deadline,
    brought: u64,
}

impl<'a> Inflow<'a> {
    pub(crate) fn begin(body: Box<dyn Read + Send>, clock: &'a dyn Clock, patience: Duration) -> Self {
        Self { body, clock, patience, span: Deadline::within(clock, patience), brought: 0 }
    }

    fn lags(&mut self, count: usize) -> bool {
        self.brought = self.brought.saturating_add(wide(count));
        if !self.span.passed(self.clock) {
            return false;
        }
        let slow = self.brought < least_in(self.patience);
        self.span = Deadline::within(self.clock, self.patience);
        self.brought = 0;
        slow
    }

    fn next(&mut self, into: &mut [u8]) -> Result<usize, BodyEnd> {
        match self.body.read(into) {
            Ok(0) => Err(BodyEnd::Early),
            Ok(count) => Ok(count),
            Err(error) if error.kind() == io::ErrorKind::TimedOut => Err(BodyEnd::Stalled),
            Err(error) => Err(BodyEnd::Cut(error.to_string())),
        }
    }

    pub(crate) fn pour(
        &mut self,
        most: u64,
        each: &mut dyn FnMut(&[u8]) -> Result<(), Failure>,
    ) -> Result<Option<BodyEnd>, Failure> {
        let mut piece = vec![0_u8; BODY_PIECE];
        let mut left = most;
        while left > 0 {
            let room = far(left).min(BODY_PIECE);
            let count = match self.next(piece.get_mut(..room).unwrap_or_default()) {
                Ok(count) => count,
                Err(ended) => return Ok(Some(ended)),
            };
            let slow = self.lags(count);
            left = left.saturating_sub(wide(count));
            each(piece.get(..count).unwrap_or_default())?;
            if slow && left > 0 {
                return Ok(Some(BodyEnd::Slow));
            }
        }
        Ok(None)
    }

    pub(crate) fn surplus(&mut self) -> BodyEnd {
        self.next(&mut [0]).map_or_else(|ended| ended, |_more| BodyEnd::Overlong)
    }
}
