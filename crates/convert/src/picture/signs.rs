const BITS_OF_A_BYTE: u32 = 8;

pub(crate) fn signs(row: &[u8], bits: u32) -> impl Iterator<Item = u8> + Clone {
    let mask = u8::MAX.unbounded_shr(BITS_OF_A_BYTE.saturating_sub(bits));
    let held = BITS_OF_A_BYTE.checked_div(bits).unwrap_or(0);
    row.iter()
        .flat_map(move |byte| (0..held).rev().map(move |place| byte.unbounded_shr(place.saturating_mul(bits)) & mask))
}
