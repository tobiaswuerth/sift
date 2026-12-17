const MOST_COUNTED: u32 = 1 << 16;
const MOST_LENGTH: u32 = 1 << 24;

#[must_use]
pub fn impact(occurrences: u32, length: u32, target: u32) -> u8 {
    let held = u64::from(occurrences.min(MOST_COUNTED));
    let target = u64::from(target.clamp(1, MOST_COUNTED));
    let length = u64::from(length.min(MOST_LENGTH));
    let weight = 255 * held * 10 * target;
    let norm = 10 * target * held + 3 * (target + 3 * length);
    u8::try_from(weight.div_ceil(norm)).unwrap_or(u8::MAX)
}

#[must_use]
pub fn rarity(passages: u64, holding: u64) -> f64 {
    let all = counted(passages);
    let with = counted(holding.min(passages));
    (1.0 + (all - with + 0.5) / (with + 0.5)).ln()
}

#[must_use]
pub fn weighed(rarity: f64, impact: u8) -> f64 {
    rarity * f64::from(impact)
}

fn counted(count: u64) -> f64 {
    f64::from(u32::try_from(count).unwrap_or(u32::MAX))
}
