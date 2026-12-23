#[must_use]
pub fn at(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

#[must_use]
pub fn far(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

#[must_use]
pub fn wide(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

#[must_use]
pub fn thin(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

const MANTISSA_BITS: u32 = 23;
const EXPONENT_MASK: u32 = 0xff;
const IMPLICIT_BIT: u32 = 1 << MANTISSA_BITS;
const SIGNIFICAND_MASK: u32 = (IMPLICIT_BIT << 1) - 1;
const EXPONENT_BIAS: u32 = 127;
const POINT_SHIFT: u32 = EXPONENT_BIAS + MANTISSA_BITS;
const MOST_SHIFT: u32 = 31;
const MOST_MAGNITUDE: u32 = 127;

#[must_use]
pub fn rounded(value: f32) -> i8 {
    let nearest = value.round();
    if nearest.is_nan() {
        return 0;
    }
    let bits = nearest.abs().to_bits();
    let exponent = (bits >> MANTISSA_BITS) & EXPONENT_MASK;
    let whole = if exponent < EXPONENT_BIAS {
        0
    } else {
        ((bits | IMPLICIT_BIT) & SIGNIFICAND_MASK) >> POINT_SHIFT.saturating_sub(exponent).min(MOST_SHIFT)
    };
    let size = i8::try_from(whole.min(MOST_MAGNITUDE)).unwrap_or(i8::MAX);
    if nearest.is_sign_negative() { size.saturating_neg() } else { size }
}

const UNIT_SLACK: f64 = 0.02;

#[must_use]
pub fn unit(vector: &[f32]) -> bool {
    let squared: f64 = vector.iter().map(|value| f64::from(*value) * f64::from(*value)).sum();
    (squared - 1.0).abs() <= UNIT_SLACK
}
