use std::iter::repeat;
use std::ops::Range;

use sift_core::num::thin;

use crate::blanks::blank;

const PAIRS_A_LANE: usize = 16;
const LANES: usize = 4;
const LANE_VALUES: usize = PAIRS_A_LANE * 2;
const RUN_VALUES: usize = LANE_VALUES * LANES;
const LEVEL_BITS: usize = 2;
const PAIR_OF_LEVELS: u16 = 0x0303;
const LEVELS_TO_ZERO: i64 = 3;
const MOST_SHADE: i64 = 21;
const MIDDLE_PARTS: i32 = 1 << 8;
const STEP_FIFTHS: i64 = 5;
const DEVIATION_FOURTHS: i64 = 4;
const SCALE_BITS: u32 = 24;
const LIKENESSES_A_UNIT: i64 = 4;
const EVEN_LIKENESS: i64 = 1 << 12;
pub const MOST_LIKENESS: u16 = (1 << 13) - 1;

type SketchRun = [u16; PAIRS_A_LANE];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hint {
    pub cluster: u32,
    pub likeness: u16,
}

#[derive(Default)]
pub struct Sketches {
    middles: Vec<i32>,
    step: i64,
    stride: usize,
    runs: Vec<SketchRun>,
    levels: Vec<Option<u32>>,
}

pub struct SketchAim {
    lanes: Vec<[SketchRun; LANES]>,
    shades: i64,
    start: i64,
    slope: i64,
}

fn shared(sum: i64, count: i64) -> i64 {
    sum.checked_div_euclid(count).unwrap_or(0)
}

fn counted(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

fn middles(centres: &[&[u8]], width: usize) -> Vec<i32> {
    let mut sums = vec![0_i32; width];
    for centre in centres {
        for (sum, value) in sums.iter_mut().zip(*centre) {
            *sum = sum.wrapping_add(i32::from(value.cast_signed()));
        }
    }
    let middle = |sum: i32| shared(i64::from(sum).saturating_mul(i64::from(MIDDLE_PARTS)), counted(centres.len()));
    sums.into_iter().map(|sum| i32::try_from(middle(sum)).unwrap_or(0)).collect()
}

fn apart(centre: &[u8], middles: &[i32]) -> u32 {
    centre.iter().zip(middles).fold(0, |sum, (value, middle)| {
        let placed = i32::from(value.cast_signed()).wrapping_mul(MIDDLE_PARTS);
        sum.wrapping_add(placed.wrapping_sub(*middle).unsigned_abs())
    })
}

fn step(centres: &[&[u8]], middles: &[i32]) -> i64 {
    let total = centres.iter().map(|centre| i64::from(apart(centre, middles))).fold(0, i64::saturating_add);
    let values = counted(centres.len()).saturating_mul(counted(middles.len()));
    shared(total.saturating_mul(STEP_FIFTHS), values.saturating_mul(DEVIATION_FOURTHS))
}

fn edge(place: i64) -> i8 {
    let whole = shared(place, i64::from(MIDDLE_PARTS)).clamp(i64::from(i8::MIN), i64::from(i8::MAX));
    i8::try_from(whole).unwrap_or(0)
}

fn levelled(centre: &[u8], edges: &[Vec<i8>], padded: usize) -> Vec<u8> {
    let mut levels = vec![0_u8; padded];
    for edge in edges {
        for ((level, value), least) in levels.iter_mut().zip(centre).zip(edge) {
            *level = level.wrapping_add(u8::from(value.cast_signed() > *least));
        }
    }
    levels
}

fn run(levels: &[u8; RUN_VALUES]) -> SketchRun {
    let mut run = [0; PAIRS_A_LANE];
    for (values, shift) in levels.as_chunks::<LANE_VALUES>().0.iter().zip((0_usize..).step_by(LEVEL_BITS)) {
        for (word, pair) in run.iter_mut().zip(values.as_chunks().0) {
            *word |= u16::from_le_bytes(*pair) << shift;
        }
    }
    run
}

fn shade(value: i64, most: i64) -> i64 {
    let doubled = value.saturating_mul(MOST_SHADE).saturating_mul(2);
    shared(doubled.saturating_add(most), most.saturating_mul(2))
}

fn raised(shade: i64) -> u8 {
    u8::try_from(shade.saturating_add(MOST_SHADE)).unwrap_or(0)
}

fn lanes(raised: &[u8; RUN_VALUES]) -> [SketchRun; LANES] {
    let mut lanes = [[0; PAIRS_A_LANE]; LANES];
    for (lane, values) in lanes.iter_mut().zip(raised.as_chunks::<LANE_VALUES>().0) {
        for (word, pair) in lane.iter_mut().zip(values.as_chunks().0) {
            *word = u16::from_be_bytes(*pair);
        }
    }
    lanes
}

fn matched(sketch: &[SketchRun], lanes: &[[SketchRun; LANES]]) -> u32 {
    let mut total = 0_u32;
    for (run, [first, second, third, fourth]) in sketch.iter().zip(lanes) {
        let mut sum = 0_u16;
        for ((((word, one), two), three), four) in run.iter().zip(first).zip(second).zip(third).zip(fourth) {
            let along = |shift: u32, asked: &u16| ((word >> shift) & PAIR_OF_LEVELS).wrapping_mul(*asked) >> 8;
            let half = along(0, one).wrapping_add(along(2, two));
            let whole = half.wrapping_add(along(4, three)).wrapping_add(along(6, four));
            sum = sum.wrapping_add(whole);
        }
        total = total.wrapping_add(u32::from(sum));
    }
    total
}

impl SketchAim {
    fn likeness(&self, sketch: &[SketchRun], levels: u32) -> u16 {
        let raised = MOST_SHADE.saturating_mul(i64::from(levels));
        let along = i64::from(matched(sketch, &self.lanes)).saturating_sub(raised);
        let doubled = along.saturating_mul(2).saturating_sub(self.shades.saturating_mul(LEVELS_TO_ZERO));
        let likeness = self.start.saturating_add(self.slope.saturating_mul(doubled)) >> SCALE_BITS;
        u16::try_from(likeness.clamp(0, i64::from(MOST_LIKENESS))).unwrap_or(0)
    }
}

impl Sketches {
    #[must_use]
    pub fn of(centres: &[u8], width: usize) -> Self {
        let all = || centres.chunks_exact(width.max(1));
        let sound: Vec<&[u8]> = all().filter(|centre| !blank(centre)).collect();
        let middles = middles(&sound, width);
        let step = step(&sound, &middles);
        let around =
            |offset: i64| middles.iter().map(|middle| edge(i64::from(*middle).saturating_add(offset))).collect();
        let edges: [Vec<i8>; 3] = [step.saturating_neg(), 0, step].map(around);
        let stride = width.div_ceil(RUN_VALUES);
        let mut runs = Vec::with_capacity(all().len().saturating_mul(stride));
        let mut levels = Vec::with_capacity(all().len());
        for centre in all() {
            let cut = levelled(centre, &edges, stride.saturating_mul(RUN_VALUES));
            runs.extend(cut.as_chunks().0.iter().map(run));
            levels.push((!blank(centre)).then(|| cut.iter().map(|level| u32::from(*level)).sum()));
        }
        Self { middles, step, stride, runs, levels }
    }

    #[must_use]
    pub fn aim(&self, code: &[i8]) -> SketchAim {
        let width = self.middles.len();
        let asked: Vec<i64> = code.iter().map(|value| i64::from(*value)).chain(repeat(0)).take(width).collect();
        let most = asked.iter().map(|value| value.saturating_abs()).max().unwrap_or(0).max(1);
        let shades: Vec<i64> = asked.iter().map(|value| shade(*value, most)).collect();
        let mut raised_shades: Vec<u8> = shades.iter().map(|shade| raised(*shade)).collect();
        raised_shades.resize(self.stride.saturating_mul(RUN_VALUES), 0);
        let products = asked.iter().zip(&self.middles).map(|(value, middle)| value.saturating_mul(i64::from(*middle)));
        let unit = i64::from(MIDDLE_PARTS).saturating_mul(counted(width));
        let likened = |parts: i64, each: i64| shared(parts.saturating_mul(LIKENESSES_A_UNIT << SCALE_BITS), each);
        SketchAim {
            lanes: raised_shades.as_chunks().0.iter().map(lanes).collect(),
            shades: shades.iter().sum(),
            start: likened(products.sum(), unit).saturating_add(EVEN_LIKENESS << SCALE_BITS),
            slope: likened(most.saturating_mul(self.step), unit.saturating_mul(MOST_SHADE).saturating_mul(2)),
        }
    }

    #[must_use]
    pub fn hints(&self, clusters: &Range<usize>, aim: &SketchAim) -> Vec<Hint> {
        let held = clusters.start.min(self.levels.len())..clusters.end.min(self.levels.len());
        let place = |cluster: usize| cluster.saturating_mul(self.stride);
        let runs = self.runs.get(place(held.start)..place(held.end)).unwrap_or_default();
        let levels = self.levels.get(held.clone()).unwrap_or_default();
        let sketched = runs.chunks_exact(self.stride.max(1)).zip(levels).zip(thin(held.start)..);
        let hints = sketched
            .filter_map(|((sketch, own), cluster)| Some(Hint { cluster, likeness: aim.likeness(sketch, (*own)?) }));
        hints.collect()
    }
}
