use std::collections::BTreeMap;

use crate::fitting::whole;
use crate::patches::{RASTER_COLOURS, Raster};

const STRETCH_BEND: f32 = -0.75;
const STRETCH_TAPS: usize = 4;
const BRIGHTEST: f32 = 255.0;
const WHOLE_FROM: f32 = 8_388_608.0;
const SIZE_PART: usize = 1 << 16;
const SIZE_PART_REAL: f32 = 65_536.0;

struct StretchTaps {
    places: [usize; STRETCH_TAPS],
    shares: [f32; STRETCH_TAPS],
}

fn real(value: usize) -> f32 {
    let part = |piece: usize| f32::from(u16::try_from(piece).unwrap_or(u16::MAX));
    part(value.div_euclid(SIZE_PART)).mul_add(SIZE_PART_REAL, part(value.rem_euclid(SIZE_PART)))
}

fn outer(far: f32) -> f32 {
    let bend = STRETCH_BEND;
    bend.mul_add(far, -5.0 * bend).mul_add(far, 8.0 * bend).mul_add(far, -4.0 * bend)
}

fn inner(near: f32) -> f32 {
    let bend = STRETCH_BEND;
    ((bend + 2.0).mul_add(near, -(bend + 3.0)) * near).mul_add(near, 1.0)
}

fn axis_taps(from: usize, to: usize) -> Vec<StretchTaps> {
    let scale = real(from) / real(to.max(1));
    let last = i64::try_from(from.saturating_sub(1)).unwrap_or(i64::MAX);
    let taps = |place: usize| {
        let source = scale.mul_add(real(place) + 0.5, -0.5);
        let low = source.floor();
        let part = source - low;
        let first = whole(f64::from(low)).saturating_sub(1);
        let at = |step: i64| usize::try_from(first.saturating_add(step).clamp(0, last)).unwrap_or(0);
        StretchTaps {
            places: [at(0), at(1), at(2), at(3)],
            shares: [outer(part + 1.0), inner(part), inner(1.0 - part), outer(2.0 - part)],
        }
    };
    (0..to).map(taps).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct StretchedPage {
    pub pixels: Vec<f32>,
    pub rows_crossed: usize,
}

struct CrossedRows<'a> {
    page: &'a Raster<'a>,
    across: Vec<StretchTaps>,
    held: BTreeMap<usize, Vec<f32>>,
    crossed: usize,
}

fn mixed(values: [f32; STRETCH_TAPS], shares: [f32; STRETCH_TAPS]) -> f32 {
    let ([first, second, third, fourth], [one, two, three, four]) = (values, shares);
    [first * one, second * two, third * three, fourth * four].iter().sum()
}

fn toned(value: f32) -> f32 {
    value.clamp(0.0, BRIGHTEST) + WHOLE_FROM - WHOLE_FROM
}

impl CrossedRows<'_> {
    fn cross(&self, row: usize) -> Vec<f32> {
        let stride = self.page.width.saturating_mul(RASTER_COLOURS);
        let start = row.saturating_mul(stride);
        let line = self.page.pixels.get(start..start.saturating_add(stride)).unwrap_or(&[]);
        let dots = line.as_chunks::<RASTER_COLOURS>().0;
        let along = |taps: &StretchTaps| {
            let [first, second, third, fourth] =
                taps.places.map(|place| dots.get(place).copied().unwrap_or_default().map(f32::from));
            let colour = |[one, two, three, four]: [f32; STRETCH_TAPS]| mixed([one, two, three, four], taps.shares);
            [
                colour([first[0], second[0], third[0], fourth[0]]),
                colour([first[1], second[1], third[1], fourth[1]]),
                colour([first[2], second[2], third[2], fourth[2]]),
            ]
        };
        self.across.iter().flat_map(along).collect()
    }

    fn down(&mut self, taps: &StretchTaps) -> Vec<f32> {
        self.held.retain(|row, _| taps.places.contains(row));
        for row in taps.places {
            if !self.held.contains_key(&row) {
                self.crossed = self.crossed.saturating_add(1);
                self.held.insert(row, self.cross(row));
            }
        }
        let [first, second, third, fourth] = taps.places.map(|row| self.held.get(&row).map_or(&[][..], Vec::as_slice));
        let beside = first.iter().zip(second).zip(third).zip(fourth);
        beside.map(|(((one, two), three), four)| toned(mixed([*one, *two, *three, *four], taps.shares))).collect()
    }
}

#[must_use]
pub fn stretched(raster: &Raster<'_>, side: usize) -> StretchedPage {
    let across = axis_taps(raster.width, side);
    let mut rows = CrossedRows { page: raster, across, held: BTreeMap::new(), crossed: 0 };
    let plane = side.saturating_mul(side);
    let mut pixels = vec![0.0; plane.saturating_mul(RASTER_COLOURS)];
    for (row, taps) in axis_taps(raster.height, side).iter().enumerate() {
        let line = rows.down(taps);
        for (colour, cells) in pixels.chunks_mut(plane.max(1)).enumerate() {
            let own = cells.iter_mut().skip(row.saturating_mul(side));
            own.zip(line.iter().skip(colour).step_by(RASTER_COLOURS)).for_each(|(cell, tone)| *cell = *tone);
        }
    }
    StretchedPage { pixels, rows_crossed: rows.crossed }
}
