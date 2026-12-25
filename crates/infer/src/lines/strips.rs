use std::iter;

use crate::fitting::whole;
use crate::lines::detected::TextLine;
use crate::lines::grey::GreyPage;
use crate::lines::sheet::inked;
use crate::lines::spans::measure;

pub const STRIP_HEIGHT: usize = 64;
const STRIP_TALL: f64 = 64.0;
const NARROWEST: i64 = 4;
const WIDEST: i64 = 8192;
const LEAST_EDGE: f64 = 3.0;
const END_ROOM: f64 = 0.09;
const LEVEL_ROOM: f64 = 0.09;
const SLANTED_ROOM: f64 = 0.18;
const LEVEL_WITHIN: f64 = 0.5;
const UPRIGHT_SHARE: f64 = 3.0;
const PLACE_BITS: u32 = 32;
const PLACE_UNIT: f64 = 4_294_967_296.0;
const PLACE_REST: i64 = (1 << PLACE_BITS) - 1;
const SHARE_BITS: u32 = 24;
const WHOLE_SHARE: i64 = 1 << SHARE_BITS;
const HALF_BLEND: i64 = 1 << (2 * SHARE_BITS - 1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineStrip {
    pub line: usize,
    pub width: usize,
    pub bytes: Vec<u8>,
}

const fn moved(from: [f64; 2], along: [f64; 2], by: f64) -> [f64; 2] {
    let ([across, down], [right, below]) = (from, along);
    [right.mul_add(by, across), below.mul_add(by, down)]
}

const fn apart(to: [f64; 2], from: [f64; 2]) -> [f64; 2] {
    moved(to, from, -1.0)
}

fn length(way: [f64; 2]) -> f64 {
    let [right, below] = way;
    right.hypot(below)
}

struct StripFrame {
    origin: [f64; 2],
    across: [f64; 2],
    down: [f64; 2],
    width: usize,
}

impl StripFrame {
    fn around(corners: [[f64; 2]; 4], room: f64) -> Option<Self> {
        let [first, second, _, fourth] = corners;
        let (side, down) = (apart(second, first), apart(fourth, first));
        let (width, height) = (length(side), length(down));
        if height < LEAST_EDGE || width < LEAST_EDGE {
            return None;
        }
        let (ends, above) = (END_ROOM * height / width, room);
        let origin = moved(moved(first, side, -ends), down, -above);
        let grown = 2.0_f64.mul_add(room, 1.0);
        let wide = whole(((2.0 * END_ROOM).mul_add(height, width) * STRIP_TALL / (height * grown)).round_ties_even());
        if !(NARROWEST..=WIDEST).contains(&wide) {
            return None;
        }
        let cells = usize::try_from(wide).unwrap_or(0);
        let across = moved([0.0; 2], side, 2.0_f64.mul_add(ends, 1.0) / measure(cells));
        Some(Self { origin, across, down: moved([0.0; 2], down, grown / STRIP_TALL), width: cells })
    }

    fn cut(&self, page: &GreyPage) -> Vec<u8> {
        let fixed = |way: [f64; 2]| way.map(|value| whole((value * PLACE_UNIT).round()));
        let (across, [drift, below]) = (fixed(self.across), fixed(self.down));
        let mut bytes = Vec::with_capacity(self.width.saturating_mul(STRIP_HEIGHT));
        let [mut left, mut top] = fixed(self.origin);
        for _ in 0..STRIP_HEIGHT {
            bytes.extend(strip_row(page, [left, top], across).take(self.width));
            left = left.saturating_add(drift);
            top = top.saturating_add(below);
        }
        bytes
    }
}

fn strip_row(page: &GreyPage, start: [i64; 2], step: [i64; 2]) -> impl Iterator<Item = u8> {
    let ([mut along, mut under], [right, sink]) = (start, step);
    let mut pair = RowPair::at(page, under >> PLACE_BITS);
    iter::repeat_with(move || {
        if under >> PLACE_BITS != pair.row {
            pair = RowPair::at(page, under >> PLACE_BITS);
        }
        let byte = pair.blended(along, under);
        along = along.saturating_add(right);
        under = under.saturating_add(sink);
        byte
    })
}

struct RowPair<'a> {
    row: i64,
    upper: &'a [u8],
    lower: &'a [u8],
}

const fn share(place: i64) -> i64 {
    (place & PLACE_REST) >> (PLACE_BITS - SHARE_BITS)
}

fn mixed(line: &[u8], along: i64) -> i64 {
    let (column, right) = (usize::try_from(along >> PLACE_BITS).unwrap_or(0), share(along));
    let [first, next] = match line.get(column..column.saturating_add(2)) {
        Some([first, next]) => [*first, *next],
        _ => [line.last().copied().unwrap_or(0); 2],
    };
    let left = i64::from(first).saturating_mul(WHOLE_SHARE.saturating_sub(right));
    left.saturating_add(i64::from(next).saturating_mul(right))
}

impl<'a> RowPair<'a> {
    fn at(page: &'a GreyPage, row: i64) -> Self {
        let last = page.height().saturating_sub(1);
        let line = |at: i64| page.row(usize::try_from(at.max(0)).unwrap_or(0).min(last));
        Self { row, upper: line(row), lower: line(row.saturating_add(1)) }
    }

    fn blended(&self, along: i64, under: i64) -> u8 {
        let below = share(under);
        let upper = mixed(self.upper, along.max(0)).saturating_mul(WHOLE_SHARE.saturating_sub(below));
        let lower = mixed(self.lower, along.max(0)).saturating_mul(below);
        let total = upper.saturating_add(lower).saturating_add(HALF_BLEND);
        u8::try_from(total >> (2 * SHARE_BITS)).unwrap_or(u8::MAX)
    }
}

fn frames(line: &TextLine) -> Vec<StripFrame> {
    let [left, top, right, bottom] = line.bounds;
    let square = [[left, top], [right, top], [right, bottom], [left, bottom]];
    if bottom - top > UPRIGHT_SHARE * (right - left) {
        let [first, second, third, fourth] = square;
        let turned = [[fourth, first, second, third], [second, third, fourth, first]];
        return turned.into_iter().filter_map(|corners| StripFrame::around(corners, SLANTED_ROOM)).collect();
    }
    let [[_, first], [_, second], _, _] = line.corners;
    let slanted = (second - first).abs() > LEVEL_WITHIN;
    let frame =
        if slanted { StripFrame::around(line.corners, SLANTED_ROOM) } else { StripFrame::around(square, LEVEL_ROOM) };
    frame.into_iter().collect()
}

#[must_use]
pub fn line_strips(page: &GreyPage, lines: &[TextLine]) -> Vec<LineStrip> {
    let strips = |(line, found): (usize, &TextLine)| {
        let cut = |frame: StripFrame| LineStrip { line, width: frame.width, bytes: frame.cut(page) };
        frames(found).into_iter().map(cut).collect::<Vec<LineStrip>>()
    };
    lines.iter().enumerate().flat_map(strips).collect()
}

#[must_use]
pub fn strips_ink(strips: &[LineStrip], width: usize) -> Vec<f32> {
    let row = STRIP_HEIGHT.saturating_mul(width);
    let mut ink = vec![0.0; strips.len().saturating_mul(row)];
    for (cells, strip) in ink.chunks_mut(row.max(1)).zip(strips) {
        for (line, bytes) in cells.chunks_mut(width.max(1)).zip(strip.bytes.chunks(strip.width.max(1))) {
            for (cell, byte) in line.iter_mut().zip(bytes) {
                *cell = inked(*byte);
            }
        }
    }
    ink
}
