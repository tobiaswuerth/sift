use crate::fitting::whole;

pub(super) struct AxisSpan {
    pub(super) first: usize,
    pub(super) shares: Vec<f64>,
}

pub(super) fn measure(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

pub(super) fn floored(value: f64) -> usize {
    usize::try_from(whole(value)).unwrap_or(0)
}

fn covered(from: usize, to: usize) -> Vec<AxisSpan> {
    let scale = measure(from) / measure(to);
    let span = |cell: usize| {
        let start = scale * measure(cell);
        let end = start + scale;
        let (first, last) = (floored(start), floored(end.ceil()));
        let part = |at: usize| {
            let (low, high) = (start.max(measure(at)), end.min(measure(at) + 1.0));
            (high - low) / scale
        };
        AxisSpan { first, shares: (first..last).map(part).collect() }
    };
    (0..to).map(span).collect()
}

fn between(from: usize, to: usize) -> Vec<AxisSpan> {
    let scale = measure(from) / measure(to);
    let span = |cell: usize| {
        let first = floored(scale * measure(cell));
        let ahead = measure(cell) + 1.0 - (measure(first) + 1.0) / scale;
        let next = ahead.max(0.0).fract();
        AxisSpan { first, shares: vec![1.0 - next, next] }
    };
    (0..to).map(span).collect()
}

pub(super) fn spans(from: [usize; 2], to: [usize; 2]) -> [Vec<AxisSpan>; 2] {
    let ([height, width], [tall, wide]) = (from, to);
    let made = if tall <= height && wide <= width { covered } else { between };
    [made(height, tall), made(width, wide)]
}
