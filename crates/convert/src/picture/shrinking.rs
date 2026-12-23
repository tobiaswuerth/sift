use sift_core::num::{far, wide};

use crate::picture::ink::COLOURS;
use crate::picture::size::PictureSize;

struct CellSpan {
    first: usize,
    last: usize,
    head: u64,
    tail: u64,
}

impl CellSpan {
    fn of(cell: u64, cells: u64, whole: u64) -> Self {
        let start = cell.saturating_mul(whole);
        let end = start.saturating_add(whole);
        let first = start.checked_div(cells).unwrap_or(0);
        let last = end.saturating_sub(1).checked_div(cells).unwrap_or(0);
        let behind = first.saturating_add(1).saturating_mul(cells).min(end);
        let tail = if last > first { end.saturating_sub(last.saturating_mul(cells)) } else { 0 };
        Self { first: far(first), last: far(last), head: behind.saturating_sub(start), tail }
    }

    fn summed(&self, pixels: &[[u8; COLOURS]], cells: u64) -> [u64; COLOURS] {
        let covered = pixels.get(self.first..=self.last).unwrap_or_default();
        let (first, rest) = covered.split_at(covered.len().min(1));
        let (inner, last) = rest.split_at(rest.len().saturating_sub(1));
        let whole = weighed([0; COLOURS], inner, 1).map(|sum| sum.saturating_mul(cells));
        weighed(weighed(whole, first, self.head), last, self.tail)
    }
}

pub(crate) struct Shrinking {
    spans: Vec<CellSpan>,
    line: Vec<u64>,
    sums: Vec<u64>,
    filled: u64,
    from: PictureSize,
    to: PictureSize,
    pixels: Vec<u8>,
}

impl Shrinking {
    pub(crate) fn new(from: PictureSize, to: PictureSize) -> Self {
        let (cells, whole) = (u64::from(to.width), u64::from(from.width));
        let shades = vec![0; to.line().saturating_mul(COLOURS)];
        Self {
            spans: (0..cells).map(|cell| CellSpan::of(cell, cells, whole)).collect(),
            line: shades.clone(),
            sums: shades,
            filled: 0,
            from,
            to,
            pixels: Vec::new(),
        }
    }

    pub(crate) fn lay(&mut self, colours: &[u8]) {
        let pixels = colours.as_chunks::<COLOURS>().0;
        for (span, sums) in self.spans.iter().zip(self.line.as_chunks_mut::<COLOURS>().0) {
            *sums = span.summed(pixels, u64::from(self.to.width));
        }
        let (weight, whole) = (u64::from(self.to.height), u64::from(self.from.height));
        let here = weight.min(whole.saturating_sub(self.filled));
        self.weigh(here);
        if self.filled == whole {
            self.close();
            self.weigh(weight.saturating_sub(here));
        }
    }

    fn weigh(&mut self, weight: u64) {
        for (sum, shade) in self.sums.iter_mut().zip(&self.line) {
            *sum = sum.saturating_add(shade.saturating_mul(weight));
        }
        self.filled = self.filled.saturating_add(weight);
    }

    fn close(&mut self) {
        let area = self.from.pixels();
        let half = area / 2;
        let mean = |sum: u64| u8::try_from(sum.saturating_add(half).checked_div(area).unwrap_or(0)).unwrap_or(u8::MAX);
        self.pixels.extend(self.sums.iter().map(|sum| mean(*sum)));
        self.sums.fill(0);
        self.filled = 0;
    }

    pub(crate) fn finish(self) -> Option<Vec<u8>> {
        let whole = self.to.pixels().saturating_mul(wide(COLOURS));
        (wide(self.pixels.len()) == whole).then_some(self.pixels)
    }
}

fn weighed(sums: [u64; COLOURS], pixels: &[[u8; COLOURS]], weight: u64) -> [u64; COLOURS] {
    pixels.iter().fold(sums, |[red, green, blue], pixel| {
        let [more_red, more_green, more_blue] = pixel.map(|shade| u64::from(shade).saturating_mul(weight));
        [red.saturating_add(more_red), green.saturating_add(more_green), blue.saturating_add(more_blue)]
    })
}
