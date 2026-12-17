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

#[must_use]
pub fn rounded(value: f32) -> i8 {
    let nearest = value.round();
    if nearest.is_nan() {
        return 0;
    }
    let bits = nearest.abs().to_bits();
    let exponent = (bits >> 23) & 0xff;
    let whole =
        if exponent < 127 { 0 } else { ((bits & 0x7f_ffff) | 0x80_0000) >> 150_u32.saturating_sub(exponent).min(31) };
    let size = i8::try_from(whole.min(127)).unwrap_or(i8::MAX);
    if nearest < 0.0 { -size } else { size }
}
