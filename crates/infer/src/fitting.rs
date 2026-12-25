use crate::patches::{RASTER_COLOURS, Raster};

const MOST_SLANT: u128 = 200;
const FILTER_REACH: f64 = 2.0;
const BEND: f64 = -0.5;
const SHARE_UNIT: i64 = 1 << 22;
const HALF_UNIT: i64 = SHARE_UNIT / 2;
const WIDE_MANTISSA: u32 = 52;
const WIDE_EXPONENT_BIAS: u64 = 1023;
const WIDE_EXPONENT_MASK: u64 = 0x7ff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelBounds {
    pub least: usize,
    pub most: usize,
}

fn broad(value: usize) -> u128 {
    u128::try_from(value).unwrap_or(u128::MAX)
}

fn rounded_even(part: u128, of: u128) -> u128 {
    let (whole, rest) = (part.checked_div(of).unwrap_or(0), part.checked_rem(of).unwrap_or(0));
    let doubled = rest.saturating_mul(2);
    let up = doubled > of || (doubled == of && !whole.is_multiple_of(2));
    whole.saturating_add(u128::from(up))
}

fn within(tall: u128, wide: u128, block: u128, bounds: PixelBounds) -> [u128; 2] {
    let (least, most, squared) = (broad(bounds.least), broad(bounds.most), block.saturating_mul(block));
    let rounded = [tall, wide].map(|side| rounded_even(side, block).saturating_mul(block));
    let area = rounded.iter().product::<u128>();
    let root = |own: u128, other: u128, pixels: u128| {
        own.saturating_mul(pixels).checked_div(other.saturating_mul(squared)).unwrap_or(0).isqrt()
    };
    if area > most {
        let side = |own: u128, other: u128| root(own, other, most).saturating_mul(block).max(block);
        return [side(tall, wide), side(wide, tall)];
    }
    if area < least {
        let side = |own: u128, other: u128| {
            let floor = root(own, other, least);
            let reached = floor.saturating_mul(floor).saturating_mul(other).saturating_mul(squared);
            floor.saturating_add(u128::from(reached < own.saturating_mul(least))).saturating_mul(block)
        };
        return [side(tall, wide), side(wide, tall)];
    }
    rounded
}

#[must_use]
pub fn fitted(height: usize, width: usize, block: usize, bounds: PixelBounds) -> Option<[usize; 2]> {
    let (mut tall, mut wide, block) = (broad(height), broad(width), broad(block));
    if tall == 0 || wide == 0 || block == 0 {
        return None;
    }
    if tall < block {
        wide = rounded_even(wide.saturating_mul(block), tall);
        tall = block;
    }
    if wide < block {
        tall = rounded_even(tall.saturating_mul(block), wide);
        wide = block;
    }
    if tall.max(wide) > MOST_SLANT.saturating_mul(tall.min(wide)) {
        return None;
    }
    Some(within(tall, wide, block, bounds).map(|side| usize::try_from(side).unwrap_or(usize::MAX)))
}

#[must_use]
pub fn edged(height: usize, width: usize, block: usize, longest: usize) -> Option<[usize; 2]> {
    let ratio = (real(height.max(width)) / real(longest.max(1))).max(1.0);
    let blocks = |side: usize| usize::try_from(whole(real(side) / ratio)).unwrap_or(0).div_ceil(block.max(1));
    let sides = [height, width].map(|side| blocks(side).saturating_mul(block));
    sides.iter().all(|side| *side > 0).then_some(sides)
}

fn real(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

pub(crate) fn whole(value: f64) -> i64 {
    let bits = value.abs().to_bits();
    let exponent = (bits >> WIDE_MANTISSA) & WIDE_EXPONENT_MASK;
    let Some(above) = exponent.checked_sub(WIDE_EXPONENT_BIAS) else { return 0 };
    let significand = (bits & ((1 << WIDE_MANTISSA) - 1)) | (1 << WIDE_MANTISSA);
    let shift = u32::try_from(u64::from(WIDE_MANTISSA).saturating_sub(above)).unwrap_or(0);
    let size = i64::try_from(significand.checked_shr(shift).unwrap_or(0)).unwrap_or(i64::MAX);
    if value.is_sign_negative() { size.saturating_neg() } else { size }
}

fn bicubic(distance: f64) -> f64 {
    let far = distance.abs();
    if far < 1.0 {
        return ((BEND + 2.0).mul_add(far, -(BEND + 3.0)) * far).mul_add(far, 1.0);
    }
    if far < 2.0 {
        return ((far - 5.0).mul_add(far, 8.0).mul_add(far, -4.0)) * BEND;
    }
    0.0
}

struct AxisShares {
    first: usize,
    shares: Vec<i64>,
}

fn axis_shares(from: usize, to: usize) -> Vec<AxisShares> {
    let scale = real(from) / real(to.max(1));
    let spread = scale.max(1.0);
    let (reach, narrowing) = (FILTER_REACH * spread, spread.recip());
    let most = i64::try_from(from).unwrap_or(i64::MAX);
    let taps = |place: usize| {
        let centre = (real(place) + 0.5) * scale;
        let first = usize::try_from(whole(centre - reach + 0.5).clamp(0, most)).unwrap_or(0);
        let last = usize::try_from(whole(centre + reach + 0.5).clamp(0, most)).unwrap_or(0);
        let raw: Vec<f64> = (first..last).map(|at| bicubic((real(at) - centre + 0.5) * narrowing)).collect();
        let total: f64 = raw.iter().sum();
        let share = |one: &f64| if total.abs() > 0.0 { one / total } else { *one };
        let unit = f64::from(u32::try_from(SHARE_UNIT).unwrap_or(u32::MAX));
        AxisShares { first, shares: raw.iter().map(|one| whole((share(one) * unit).round())).collect() }
    };
    (0..to).map(taps).collect()
}

fn mixed<'a>(shares: &AxisShares, bytes: impl Iterator<Item = &'a u8>) -> u8 {
    let weighed = shares.shares.iter().zip(bytes).map(|(share, byte)| share.saturating_mul(i64::from(*byte)));
    let total = weighed.fold(HALF_UNIT, i64::saturating_add);
    u8::try_from(total.div_euclid(SHARE_UNIT).clamp(0, i64::from(u8::MAX))).unwrap_or(u8::MAX)
}

struct Plane {
    height: usize,
    width: usize,
    pixels: Vec<u8>,
}

impl Plane {
    fn across(&self, width: usize) -> Self {
        let shares = axis_shares(self.width, width);
        let places = (0..self.height).flat_map(|line| shares.iter().map(move |held| (line, held)));
        let dots = places.flat_map(|(line, held)| (0..RASTER_COLOURS).map(move |colour| (line, held, colour)));
        let dot = |(line, held, colour): (usize, &AxisShares, usize)| {
            let start = line.saturating_mul(self.width).saturating_add(held.first).saturating_mul(RASTER_COLOURS);
            mixed(held, self.pixels.iter().skip(start.saturating_add(colour)).step_by(RASTER_COLOURS))
        };
        Self { height: self.height, width, pixels: dots.map(dot).collect() }
    }

    fn down(&self, height: usize) -> Self {
        let shares = axis_shares(self.height, height);
        let stride = self.width.saturating_mul(RASTER_COLOURS);
        let dots = shares.iter().flat_map(|held| (0..stride).map(move |at| (held, at)));
        let dot = |(held, at): (&AxisShares, usize)| {
            let start = held.first.saturating_mul(stride).saturating_add(at);
            mixed(held, self.pixels.iter().skip(start).step_by(stride.max(1)))
        };
        Self { height, width: self.width, pixels: dots.map(dot).collect() }
    }
}

#[must_use]
pub fn resampled(raster: &Raster<'_>, height: usize, width: usize) -> Vec<u8> {
    let given = Plane { height: raster.height, width: raster.width, pixels: raster.pixels.to_vec() };
    let levelled = if width == given.width { given } else { given.across(width) };
    if height == levelled.height { levelled.pixels } else { levelled.down(height).pixels }
}
