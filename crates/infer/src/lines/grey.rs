use crate::fitting::whole;
use crate::hands::{by_hands, hands_for};
use crate::lines::spans::{AxisSpan, floored, measure, spans};
use crate::patches::{RASTER_COLOURS, Raster};
use crate::session::Breakdown;

const RED_SHARE: u32 = 9_798;
const GREEN_SHARE: u32 = 19_235;
const BLUE_SHARE: u32 = 3_735;
const GREY_BITS: u32 = 15;
const HALF_GREY: u32 = 1 << (GREY_BITS - 1);
const TONES: usize = 1 << u8::BITS;
const COUNTED_BESIDE: usize = 4;
const SHEET_HANDS: &str = "sift-model-sheets";
const LEAST_SHEET_ROWS: usize = 128;
const MIDDLE_SHARE: f64 = 0.5;
const BRIGHT_SHARE: f64 = 0.95;
const LEAST_DIM_BRIGHT: f64 = 40.0;
const LEAST_CLEAR_BRIGHT: f64 = 200.0;
const LEAST_DIM_MIDDLE: f64 = 25.0;
const LEAST_CLEAR_MIDDLE: f64 = 150.0;
const LIFTED_BRIGHT: f64 = 242.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GreyPage {
    height: usize,
    width: usize,
    bytes: Vec<u8>,
}

fn grey([red, green, blue]: [u8; RASTER_COLOURS]) -> u8 {
    let part = |colour: u8, share: u32| u32::from(colour).wrapping_mul(share);
    let mixed = part(red, RED_SHARE).wrapping_add(part(green, GREEN_SHARE)).wrapping_add(part(blue, BLUE_SHARE));
    let [byte, ..] = (mixed.wrapping_add(HALF_GREY) >> GREY_BITS).to_le_bytes();
    byte
}

fn add_tone(counts: &mut [usize; TONES], byte: u8) {
    let Some(held) = counts.get_mut(usize::from(byte)) else { return };
    *held = held.saturating_add(1);
}

struct Tones {
    counts: Vec<usize>,
    total: usize,
}

impl Tones {
    fn of(bytes: &[u8]) -> Self {
        let mut beside = [[0_usize; TONES]; COUNTED_BESIDE];
        for dots in bytes.chunks(COUNTED_BESIDE) {
            beside.iter_mut().zip(dots).for_each(|(counts, byte)| add_tone(counts, *byte));
        }
        let count = |tone: usize| beside.iter().filter_map(|counts| counts.get(tone)).sum();
        Self { counts: (0..TONES).map(count).collect(), total: bytes.len() }
    }

    fn ranked(&self, rank: usize) -> f64 {
        let mut passed = 0_usize;
        let reached = |count: &usize| {
            passed = passed.saturating_add(*count);
            passed > rank
        };
        self.counts.iter().position(reached).map_or(0.0, measure)
    }

    fn at(&self, share: f64) -> f64 {
        let last = self.total.saturating_sub(1);
        let place = share * measure(last);
        let low = floored(place);
        let (below, above) = (self.ranked(low), self.ranked(low.saturating_add(1).min(last)));
        (above - below).mul_add(place.fract(), below)
    }
}

fn mixed(row: &[f64], span: &AxisSpan) -> u8 {
    let held = row.iter().skip(span.first).zip(&span.shares);
    let total: f64 = held.map(|(value, share)| value * share).sum();
    u8::try_from(whole(total.round_ties_even())).unwrap_or(u8::MAX)
}

impl GreyPage {
    #[must_use]
    pub fn of(raster: &Raster<'_>) -> Self {
        let bytes = raster.pixels.as_chunks::<RASTER_COLOURS>().0.iter().copied().map(grey).collect();
        Self { height: raster.height, width: raster.width, bytes }.lifted()
    }

    #[must_use]
    pub const fn height(&self) -> usize {
        self.height
    }

    #[must_use]
    pub const fn width(&self) -> usize {
        self.width
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(super) fn row(&self, row: usize) -> &[u8] {
        let start = row.saturating_mul(self.width);
        self.bytes.get(start..start.saturating_add(self.width)).unwrap_or(&[])
    }

    fn lifted(mut self) -> Self {
        let tones = Tones::of(&self.bytes);
        let (middle, bright) = (tones.at(MIDDLE_SHARE), tones.at(BRIGHT_SHARE));
        let dim_bright = (LEAST_DIM_BRIGHT..LEAST_CLEAR_BRIGHT).contains(&bright);
        if !dim_bright || !(LEAST_DIM_MIDDLE..LEAST_CLEAR_MIDDLE).contains(&middle) {
            return self;
        }
        let gain = LIFTED_BRIGHT / bright;
        let lift = |tone: u8| u8::try_from(whole(f64::from(tone) * gain)).unwrap_or(u8::MAX);
        let table: Vec<u8> = (0..=u8::MAX).map(lift).collect();
        for byte in &mut self.bytes {
            *byte = table.get(usize::from(*byte)).copied().unwrap_or(u8::MAX);
        }
        self
    }

    fn gather(&self, rows: &AxisSpan, gathered: &mut [f64]) {
        gathered.fill(0.0);
        for (row, share) in (rows.first..).zip(&rows.shares) {
            for (held, byte) in gathered.iter_mut().zip(self.row(row)) {
                *held += f64::from(*byte) * share;
            }
        }
    }

    pub(super) fn resized(&self, sides: [usize; 2], hands: usize) -> Result<Self, Breakdown> {
        let [height, width] = sides;
        let [down, across] = spans([self.height, self.width], sides);
        let laid = |_: usize, group: &[AxisSpan]| -> Vec<u8> {
            let mut gathered = vec![0.0_f64; self.width];
            let mut bytes = Vec::with_capacity(group.len().saturating_mul(width));
            for rows in group {
                self.gather(rows, &mut gathered);
                bytes.extend(across.iter().map(|span| mixed(&gathered, span)));
            }
            bytes
        };
        let bytes = by_hands(SHEET_HANDS, &down, hands_for(height, LEAST_SHEET_ROWS, hands), laid)?;
        Ok(Self { height, width, bytes })
    }
}
