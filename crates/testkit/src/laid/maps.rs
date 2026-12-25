use crate::laid::rows::{TokenRows, real};

const MAP_EPS: f32 = 1.0e-5;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FeatureMap {
    pub(crate) channels: usize,
    pub(crate) side: usize,
    pub(crate) values: Vec<f32>,
}

pub(crate) struct MapKernel<'a> {
    pub(crate) weight: &'a [f32],
    pub(crate) bias: &'a [f32],
    pub(crate) outputs: usize,
    pub(crate) side: usize,
    pub(crate) stride: usize,
    pub(crate) groups: usize,
    pub(crate) dilation: usize,
}

pub(crate) struct MapNorm<'a> {
    pub(crate) weight: &'a [f32],
    pub(crate) bias: &'a [f32],
    pub(crate) mean: &'a [f32],
    pub(crate) spread: &'a [f32],
}

fn held(values: &[f32], place: usize) -> f32 {
    values.get(place).copied().unwrap_or(0.0)
}

struct Tap {
    channel: usize,
    row: usize,
    column: usize,
}

fn at(map: &FeatureMap, tap: &Tap) -> f32 {
    if tap.row >= map.side || tap.column >= map.side {
        return 0.0;
    }
    let plane = tap.channel.saturating_mul(map.side).saturating_mul(map.side);
    held(&map.values, plane.saturating_add(tap.row.saturating_mul(map.side)).saturating_add(tap.column))
}

fn mapped(channels: usize, side: usize, cell: impl Fn(&Tap) -> f32) -> FeatureMap {
    let cells = (0..channels).flat_map(|channel| (0..side).map(move |row| (channel, row)));
    let taps = cells.flat_map(|(channel, row)| (0..side).map(move |column| Tap { channel, row, column }));
    FeatureMap { channels, side, values: taps.map(|tap| cell(&tap)).collect() }
}

pub(crate) fn squared(rows: &TokenRows, first: usize, side: usize) -> FeatureMap {
    let value = |tap: &Tap| {
        let cell = first.saturating_add(tap.row.saturating_mul(side)).saturating_add(tap.column);
        held(&rows.values, cell.saturating_mul(rows.width).saturating_add(tap.channel))
    };
    mapped(rows.width, side, value)
}

struct KernelReach {
    pad: usize,
    each: usize,
    group_outputs: usize,
}

fn tapped(map: &FeatureMap, kernel: &MapKernel<'_>, reach: &KernelReach, tap: &Tap) -> f32 {
    let (wide, area) = (kernel.side.max(1), kernel.side.saturating_mul(kernel.side).max(1));
    let first = tap.channel.div_euclid(reach.group_outputs).saturating_mul(reach.each);
    let block = tap.channel.saturating_mul(reach.each).saturating_mul(area);
    let weights = kernel.weight.iter().skip(block).take(reach.each.saturating_mul(area));
    let seen = |(place, weight): (usize, &f32)| {
        let (inner, spot) = (place.div_euclid(area), place.rem_euclid(area));
        let below = spot.div_euclid(wide).saturating_mul(kernel.dilation);
        let beside = spot.rem_euclid(wide).saturating_mul(kernel.dilation);
        let row = tap.row.saturating_mul(kernel.stride).saturating_add(below).checked_sub(reach.pad)?;
        let column = tap.column.saturating_mul(kernel.stride).saturating_add(beside).checked_sub(reach.pad)?;
        Some(weight * at(map, &Tap { channel: first.saturating_add(inner), row, column }))
    };
    held(kernel.bias, tap.channel) + weights.enumerate().filter_map(seen).sum::<f32>()
}

impl FeatureMap {
    pub(crate) fn convolved(&self, kernel: &MapKernel<'_>) -> Self {
        let pad = kernel.side.saturating_sub(1).div_euclid(2).saturating_mul(kernel.dilation);
        let span = kernel.side.saturating_sub(1).saturating_mul(kernel.dilation);
        let free = self.side.saturating_add(pad.saturating_mul(2)).saturating_sub(span).saturating_sub(1);
        let side = free.div_euclid(kernel.stride.max(1)).saturating_add(1);
        let each = self.channels.checked_div(kernel.groups).unwrap_or(0);
        let group_outputs = kernel.outputs.checked_div(kernel.groups).unwrap_or(1).max(1);
        let reach = KernelReach { pad, each, group_outputs };
        mapped(kernel.outputs, side, |tap| tapped(self, kernel, &reach, tap))
    }

    pub(crate) fn normed(&self, norm: &MapNorm<'_>) -> Self {
        let cell = |tap: &Tap| {
            let scale = held(norm.weight, tap.channel) / (held(norm.spread, tap.channel) + MAP_EPS).sqrt();
            (at(self, tap) - held(norm.mean, tap.channel)).mul_add(scale, held(norm.bias, tap.channel))
        };
        mapped(self.channels, self.side, cell)
    }

    pub(crate) fn fired(&self, firing: fn(f32) -> f32) -> Self {
        Self {
            channels: self.channels,
            side: self.side,
            values: self.values.iter().map(|value| firing(*value)).collect(),
        }
    }

    pub(crate) fn edge_padded(&self) -> Self {
        mapped(self.channels, self.side.saturating_add(1), |tap| at(self, tap))
    }

    pub(crate) fn pooled(&self) -> Self {
        let cell = |tap: &Tap| {
            let corners = [[0, 0], [0, 1], [1, 0], [1, 1]];
            let seen = corners.map(|[down, across]| {
                let (row, column) = (tap.row.saturating_add(down), tap.column.saturating_add(across));
                at(self, &Tap { channel: tap.channel, row, column })
            });
            seen.into_iter().fold(f32::MIN, f32::max)
        };
        mapped(self.channels, self.side.saturating_sub(1), cell)
    }

    pub(crate) fn doubled(&self) -> Self {
        let cell = |tap: &Tap| {
            at(self, &Tap { channel: tap.channel, row: tap.row.div_euclid(2), column: tap.column.div_euclid(2) })
        };
        mapped(self.channels, self.side.saturating_mul(2), cell)
    }

    pub(crate) fn beside(&self, other: &Self) -> Self {
        let values = self.values.iter().chain(&other.values).copied().collect();
        Self { channels: self.channels.saturating_add(other.channels), side: self.side, values }
    }

    pub(crate) fn plus(&self, other: &Self) -> Self {
        let values = self.values.iter().zip(&other.values).map(|(one, two)| one + two).collect();
        Self { channels: self.channels, side: self.side, values }
    }

    pub(crate) fn lined(&self) -> TokenRows {
        let cells = self.side.saturating_mul(self.side);
        let token =
            |cell: usize| (0..self.channels).map(move |channel| channel.saturating_mul(cells).saturating_add(cell));
        let values = (0..cells).flat_map(token).map(|place| held(&self.values, place)).collect();
        TokenRows { width: self.channels, values }
    }

    pub(crate) fn sampled(&self, channel: usize, across: f32, down: f32) -> f32 {
        let wanted = |share: f32| share.mul_add(real(self.side), -0.5);
        let near = |place: usize, spot: f32| (1.0 - (real(place) - spot).abs()).max(0.0);
        let cells = (0..self.side).flat_map(|row| (0..self.side).map(move |column| (row, column)));
        let weighed = |(row, column): (usize, usize)| {
            near(row, wanted(down)) * near(column, wanted(across)) * at(self, &Tap { channel, row, column })
        };
        cells.map(weighed).sum()
    }
}
