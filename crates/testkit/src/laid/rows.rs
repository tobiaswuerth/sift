use crate::recited::shared_out;

const ROW_EPS: f32 = 1.0e-5;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TokenRows {
    pub(crate) width: usize,
    pub(crate) values: Vec<f32>,
}

pub(crate) struct Dense<'a> {
    pub(crate) weight: &'a [f32],
    pub(crate) bias: &'a [f32],
}

pub(crate) fn real(value: usize) -> f32 {
    f32::from(u16::try_from(value).unwrap_or(u16::MAX))
}

impl TokenRows {
    pub(crate) fn rows(&self) -> impl Iterator<Item = &[f32]> {
        self.values.chunks(self.width.max(1))
    }

    pub(crate) fn linear(&self, dense: &Dense<'_>) -> Self {
        let outputs = dense.bias.len();
        let one = |row: &[f32]| {
            let weights = dense.weight.chunks(self.width.max(1)).zip(dense.bias);
            weights
                .map(|(weight, bias)| weight.iter().zip(row).map(|(one, two)| one * two).sum::<f32>() + bias)
                .collect::<Vec<f32>>()
        };
        Self { width: outputs, values: self.rows().flat_map(one).collect() }
    }

    pub(crate) fn evened(&self, dense: &Dense<'_>) -> Self {
        let one = |row: &[f32]| {
            let count = real(row.len());
            let mean = row.iter().sum::<f32>() / count;
            let spread = row.iter().map(|value| (value - mean) * (value - mean)).sum::<f32>() / count;
            let scaled = row.iter().zip(dense.weight.iter().zip(dense.bias));
            scaled
                .map(|(value, (weight, bias))| ((value - mean) / (spread + ROW_EPS).sqrt()).mul_add(*weight, *bias))
                .collect::<Vec<f32>>()
        };
        Self { width: self.width, values: self.rows().flat_map(one).collect() }
    }

    pub(crate) fn fired(&self, firing: fn(f32) -> f32) -> Self {
        Self { width: self.width, values: self.values.iter().map(|value| firing(*value)).collect() }
    }

    pub(crate) fn plus(&self, other: &Self) -> Self {
        Self { width: self.width, values: self.values.iter().zip(&other.values).map(|(one, two)| one + two).collect() }
    }

    pub(crate) fn taken(&self, picks: &[usize]) -> Self {
        let values = picks.iter().filter_map(|pick| self.rows().nth(*pick)).flatten().copied().collect();
        Self { width: self.width, values }
    }

    pub(crate) fn attended(&self, keys: &Self, values: &Self, heads: usize) -> Self {
        let each = self.width.checked_div(heads).unwrap_or(0).max(1);
        let one = |asking: &[f32]| {
            let mixed = |number: usize| mixed_head(&HeadGiven { asking, keys, values, each }, number);
            (0..heads).flat_map(mixed).collect::<Vec<f32>>()
        };
        Self { width: self.width, values: self.rows().flat_map(one).collect() }
    }
}

struct HeadGiven<'a> {
    asking: &'a [f32],
    keys: &'a TokenRows,
    values: &'a TokenRows,
    each: usize,
}

fn mixed_head(given: &HeadGiven<'_>, number: usize) -> Vec<f32> {
    let each = given.each;
    let head = |row: &[f32]| -> Vec<f32> { row.iter().skip(number.saturating_mul(each)).take(each).copied().collect() };
    let scale = real(each).sqrt().recip();
    let own = head(given.asking);
    let met = |key: &[f32]| own.iter().zip(head(key)).map(|(one, two)| one * two).sum::<f32>() * scale;
    let shares = shared_out(&given.keys.rows().map(met).collect::<Vec<f32>>());
    let mut total = vec![0.0_f32; each];
    for (share, value) in shares.iter().zip(given.values.rows()) {
        total.iter_mut().zip(head(value)).for_each(|(sum, part)| *sum += share * part);
    }
    total
}
