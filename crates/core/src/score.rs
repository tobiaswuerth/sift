use crate::num::wide;

const MOST_COUNTED: u32 = 1 << 16;
const MOST_LENGTH: u32 = 1 << 24;
const GRAIN: f64 = 1e9;

#[must_use]
pub fn impact(occurrences: u32, length: u32, target: u32) -> u8 {
    let held = u64::from(occurrences.min(MOST_COUNTED));
    let target = u64::from(target.clamp(1, MOST_COUNTED));
    let length = u64::from(length.min(MOST_LENGTH));
    let weight = 255_u64.saturating_mul(held).saturating_mul(10).saturating_mul(target);
    let spread = target.saturating_add(length.saturating_mul(3)).saturating_mul(3);
    let norm = 10_u64.saturating_mul(target).saturating_mul(held).saturating_add(spread);
    u8::try_from(weight.div_ceil(norm)).unwrap_or(u8::MAX)
}

#[must_use]
pub fn rarity(passages: u64, holding: u64) -> f64 {
    let all = counted(passages);
    let with = counted(holding.min(passages));
    ((all - with + 0.5) / (with + 0.5)).ln_1p()
}

#[must_use]
pub fn weighed(rarity: f64, impact: u8) -> f64 {
    rarity * f64::from(impact)
}

fn counted(count: u64) -> f64 {
    f64::from(u32::try_from(count).unwrap_or(u32::MAX))
}

fn population(scores: &[f64], zeros: usize) -> f64 {
    counted(wide(scores.len().saturating_add(zeros)))
}

#[derive(Clone, Copy, Debug)]
pub struct Scale {
    mean: f64,
    spread: Option<f64>,
}

impl Scale {
    #[must_use]
    pub fn of(scores: &[f64], zeros: usize) -> Self {
        Self::resolved(scores, zeros, population(scores, zeros) * f64::EPSILON)
    }

    #[must_use]
    pub fn of_singles(scores: &[f32]) -> Self {
        let widened: Vec<f64> = scores.iter().map(|score| f64::from(*score)).collect();
        Self::resolved(&widened, 0, f64::from(f32::EPSILON))
    }

    fn resolved(scores: &[f64], zeros: usize, resolution: f64) -> Self {
        let count = population(scores, zeros);
        let mean = scores.iter().sum::<f64>() / count;
        let apart = scores.iter().map(|score| (score - mean).powi(2)).sum::<f64>();
        let spread = (counted(wide(zeros)).mul_add(mean.powi(2), apart) / count).sqrt();
        let rounding = resolution * mean.abs();
        Self { mean, spread: Some(spread).filter(|spread| *spread > rounding) }
    }

    #[must_use]
    pub fn scaled(&self, score: f64) -> f64 {
        let grains = self.spread.map_or(0.0, |spread| ((score - self.mean) / spread * GRAIN).round());
        if grains == 0.0 { 0.0 } else { grains / GRAIN }
    }
}
