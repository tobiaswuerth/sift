use crate::fitting::whole;
use crate::patches::{RASTER_COLOURS, Raster};

const STRETCH_BEND: f32 = -0.75;
const STRETCH_TAPS: usize = 4;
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

struct TappedRows<'a> {
    held: [&'a [u8]; STRETCH_TAPS],
    shares: [f32; STRETCH_TAPS],
}

fn dot(rows: &TappedRows<'_>, columns: &StretchTaps, colour: usize) -> f32 {
    let seen = |line: &[u8], place: usize| {
        let at = place.saturating_mul(RASTER_COLOURS).saturating_add(colour);
        line.get(at).copied().map_or(0.0, f32::from)
    };
    let along = |line: &[u8]| {
        columns.places.iter().zip(columns.shares).map(|(place, share)| seen(line, *place) * share).sum::<f32>()
    };
    let mixed: f32 = rows.held.iter().zip(rows.shares).map(|(line, share)| along(line) * share).sum();
    let byte = whole(f64::from(mixed.clamp(0.0, 255.0).round_ties_even()));
    f32::from(u8::try_from(byte).unwrap_or(u8::MAX))
}

#[must_use]
pub fn stretched(raster: &Raster<'_>, side: usize) -> Vec<f32> {
    let (across, down) = (axis_taps(raster.width, side), axis_taps(raster.height, side));
    let stride = raster.width.saturating_mul(RASTER_COLOURS);
    let line = |row: usize| {
        let start = row.saturating_mul(stride);
        raster.pixels.get(start..start.saturating_add(stride)).unwrap_or(&[])
    };
    let tapped = |taps: &StretchTaps| TappedRows { held: taps.places.map(line), shares: taps.shares };
    let rows: Vec<TappedRows<'_>> = down.iter().map(tapped).collect();
    let planes = (0..RASTER_COLOURS).flat_map(|colour| rows.iter().map(move |held| (colour, held)));
    planes.flat_map(|(colour, held)| across.iter().map(move |columns| dot(held, columns, colour))).collect()
}
