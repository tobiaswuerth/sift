use std::cmp::Reverse;
use std::time::Duration;

use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer};

pub const MOST_TIMING_SHAPES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimingShape {
    pub rows: u32,
    pub tokens: u32,
    pub micros: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Timing {
    pub shapes: Vec<TimingShape>,
}

#[derive(Clone, Copy)]
struct TimingPoint {
    area: u64,
    micros: u32,
}

impl Timing {
    #[must_use]
    pub fn estimate(&self, rows: u32, tokens: u32) -> Option<Duration> {
        if rows == 0 || tokens == 0 {
            return None;
        }
        let area = u64::from(rows).checked_mul(u64::from(tokens))?;
        let lower = self.lower(area);
        let upper = self.upper(area);
        let micros: u128 = match (lower, upper) {
            (Some(low), Some(high)) if low.area == high.area => u128::from(low.micros.max(high.micros)),
            (Some(low), Some(high)) => {
                let base = u128::from(low.micros);
                let peak = u128::from(high.micros.max(low.micros));
                let rise = peak.checked_sub(base)?;
                let span = u128::from(high.area.checked_sub(low.area)?);
                let offset = u128::from(area.checked_sub(low.area)?);
                base.checked_add(rise.checked_mul(offset)?.checked_div(span)?)?
            }
            (Some(low), None) => {
                let total = u128::from(low.micros).checked_mul(u128::from(area))?;
                total.checked_div(u128::from(low.area))?
            }
            (None, Some(high)) => u128::from(high.micros),
            (None, None) => return None,
        };
        u64::try_from(micros).map_or(None, |found| Some(Duration::from_micros(found)))
    }

    fn lower(&self, area: u64) -> Option<TimingPoint> {
        self.points().filter(|point| point.area <= area).max_by_key(|point| (point.area, point.micros))
    }

    fn upper(&self, area: u64) -> Option<TimingPoint> {
        self.points().filter(|point| point.area >= area).min_by_key(|point| (point.area, Reverse(point.micros)))
    }

    fn points(&self) -> impl Iterator<Item = TimingPoint> + '_ {
        self.shapes.iter().take(MOST_TIMING_SHAPES).filter_map(|shape| {
            if shape.rows == 0 || shape.tokens == 0 || shape.micros == 0 {
                return None;
            }
            let area = u64::from(shape.rows).checked_mul(u64::from(shape.tokens))?;
            Some(TimingPoint { area, micros: shape.micros })
        })
    }
}

pub(crate) fn write_timing(writer: &mut Writer, timing: &Timing) {
    writer.number(wide(timing.shapes.len()));
    for shape in &timing.shapes {
        writer.number(u64::from(shape.rows));
        writer.number(u64::from(shape.tokens));
        writer.number(u64::from(shape.micros));
    }
}

pub(crate) fn read_timing(reader: &mut Reader<'_>) -> Result<Timing, Damaged> {
    let count = reader.number()?;
    if count > wide(MOST_TIMING_SHAPES) {
        return Err(Damaged);
    }
    let shapes = (0..count).map(|_| timing_shape(reader)).collect::<Result<Vec<TimingShape>, Damaged>>()?;
    Ok(Timing { shapes })
}

fn timing_shape(reader: &mut Reader<'_>) -> Result<TimingShape, Damaged> {
    let rows = reader.small()?;
    let tokens = reader.small()?;
    let micros = reader.small()?;
    if rows == 0 || tokens == 0 || micros == 0 {
        return Err(Damaged);
    }
    Ok(TimingShape { rows, tokens, micros })
}
