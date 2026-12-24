use sift_model::onnx::Element;
use sift_model::weights::Scalar;

const SIGN: u16 = 0x8000;
const INFINITY: u16 = 0x7c00;
const NAN: u16 = 0x7e00;
const HALF_MANTISSA_MASK: u16 = 0x03ff;
const HALF_EXPONENT_ONE: u16 = 0x0400;
const F32_MANTISSA_BITS: u32 = 23;
const F32_MANTISSA_MASK: u32 = 0x007f_ffff;
const F32_EXPONENT_MASK: u32 = 0xff;
const F32_SIGN_SHIFT: u32 = 16;
const F32_EXPONENT_SHIFT: u32 = 23;
const F32_INFINITE_EXPONENT: i32 = 0xff;
const F32_ZERO_EXPONENT: i32 = 0;
const NORMAL_LOW: i32 = 113;
const NORMAL_HIGH: i32 = 142;
const NORMAL_OUT_BIAS: i32 = 112;
const SUBNORMAL_SHIFT_BASE: i32 = 126;
const ROUND_SHIFT: u32 = 13;
const HALF_EXPONENT_LIMIT: u32 = 0x1f;
const F64_SIGN: u64 = 1 << 63;
const F64_SIGN_SHIFT: u32 = 32;
const F64_ROUND_SHIFT: u32 = 29;
const F64_TO_F32_BIAS: u64 = 896 << F32_MANTISSA_BITS;
const F32_LEAST_NORMAL: u64 = 1 << F32_MANTISSA_BITS;
const F32_INFINITY: u64 = 0xff << F32_MANTISSA_BITS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Precision {
    Single,
    Half,
}

impl Precision {
    pub(crate) const fn element(self) -> Element {
        match self {
            Self::Single => Element::Float,
            Self::Half => Element::Float16,
        }
    }

    pub(crate) const fn scalar(self) -> Scalar {
        match self {
            Self::Single => Scalar::F32,
            Self::Half => Scalar::F16,
        }
    }

    pub(crate) const fn bytes(self) -> u64 {
        match self {
            Self::Single => 4,
            Self::Half => 2,
        }
    }

    pub(crate) const fn is_half(self) -> bool {
        matches!(self, Self::Half)
    }
}

#[must_use]
pub fn halved(value: f32) -> Option<u16> {
    let bits = value.to_bits();
    let sign = u16::try_from((bits >> F32_SIGN_SHIFT) & u32::from(SIGN)).unwrap_or(0);
    let exponent = i32::try_from((bits >> F32_EXPONENT_SHIFT) & F32_EXPONENT_MASK).unwrap_or(0);
    let mantissa = bits & F32_MANTISSA_MASK;
    if exponent == F32_INFINITE_EXPONENT {
        return Some(sign.saturating_add(if mantissa == 0 { INFINITY } else { NAN }));
    }
    if exponent == F32_ZERO_EXPONENT {
        return Some(sign);
    }
    if exponent > NORMAL_HIGH {
        return None;
    }
    if exponent < NORMAL_LOW {
        return Some(subnormal(sign, exponent, mantissa));
    }
    normal(sign, exponent, mantissa)
}

fn subnormal(sign: u16, exponent: i32, mantissa: u32) -> u16 {
    let significand = F32_LEAST_NORMAL.saturating_add(u64::from(mantissa));
    let shift = u32::try_from(SUBNORMAL_SHIFT_BASE.saturating_sub(exponent)).unwrap_or(u32::MAX);
    let rounded = rounded_right(significand, shift);
    if rounded == u64::from(HALF_EXPONENT_ONE) {
        return sign.saturating_add(HALF_EXPONENT_ONE);
    }
    let field = u16::try_from(rounded).unwrap_or(0) & HALF_MANTISSA_MASK;
    sign.saturating_add(field)
}

fn normal(sign: u16, exponent: i32, mantissa: u32) -> Option<u16> {
    let mut field = u32::try_from(exponent.checked_sub(NORMAL_OUT_BIAS).unwrap_or(0)).unwrap_or(0);
    let mut rounded = rounded_right(u64::from(mantissa), ROUND_SHIFT);
    if rounded == u64::from(HALF_EXPONENT_ONE) {
        rounded = 0;
        field = field.checked_add(1)?;
    }
    if field >= HALF_EXPONENT_LIMIT {
        return None;
    }
    let exponent_bits = u16::try_from(field << 10).unwrap_or(0);
    let mantissa_bits = u16::try_from(rounded).unwrap_or(0) & HALF_MANTISSA_MASK;
    Some(sign.saturating_add(exponent_bits).saturating_add(mantissa_bits))
}

const fn rounded_right(value: u64, shift: u32) -> u64 {
    let Some(unit) = 1_u64.checked_shl(shift) else { return 0 };
    let quotient = value >> shift;
    let mask = unit.saturating_sub(1);
    let remainder = value & mask;
    let halfway = 1_u64 << shift.saturating_sub(1);
    let round_up = remainder > halfway || (remainder == halfway && quotient & 1 == 1);
    if round_up { quotient.saturating_add(1) } else { quotient }
}

#[must_use]
pub fn narrowed(value: f64) -> f32 {
    let bits = value.to_bits();
    let sign = u32::try_from((bits & F64_SIGN) >> F64_SIGN_SHIFT).unwrap_or(0);
    let rounded = rounded_right(bits & !F64_SIGN, F64_ROUND_SHIFT).saturating_sub(F64_TO_F32_BIAS);
    let size = if rounded < F32_LEAST_NORMAL { 0 } else { rounded.min(F32_INFINITY) };
    f32::from_bits(sign.saturating_add(u32::try_from(size).unwrap_or(0)))
}
