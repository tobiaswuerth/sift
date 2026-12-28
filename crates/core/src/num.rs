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

const HALF_BITS: u32 = 32;
const HALF_SPAN: f64 = 4_294_967_296.0;

#[must_use]
pub fn real(value: u64) -> f64 {
    let high = u32::try_from(value >> HALF_BITS).unwrap_or(u32::MAX);
    let low = u32::try_from(value & u64::from(u32::MAX)).unwrap_or(u32::MAX);
    f64::from(high).mul_add(HALF_SPAN, f64::from(low))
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

const WIDE_MANTISSA: u32 = 52;
const WIDE_EXPONENT_BIAS: u64 = 1023;
const WIDE_EXPONENT_MASK: u64 = 0x7ff;

#[must_use]
pub fn whole(value: f64) -> i64 {
    if value.is_nan() {
        return 0;
    }
    let bits = value.abs().to_bits();
    let exponent = (bits >> WIDE_MANTISSA) & WIDE_EXPONENT_MASK;
    let Some(above) = exponent.checked_sub(WIDE_EXPONENT_BIAS) else { return 0 };
    let significand = (bits & ((1 << WIDE_MANTISSA) - 1)) | (1 << WIDE_MANTISSA);
    let mantissa = u64::from(WIDE_MANTISSA);
    let shifted = |by: u64| u32::try_from(by).ok();
    let size = if above <= mantissa {
        shifted(mantissa.saturating_sub(above)).and_then(|by| significand.checked_shr(by)).unwrap_or(0)
    } else {
        let raised = shifted(above.saturating_sub(mantissa))
            .and_then(|by| significand.checked_shl(by).filter(|raised| raised.checked_shr(by) == Some(significand)));
        raised.unwrap_or(u64::MAX)
    };
    let size = i64::try_from(size).unwrap_or(i64::MAX);
    if value.is_sign_negative() { size.saturating_neg() } else { size }
}
