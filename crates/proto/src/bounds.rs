use crate::block::MOST_MESSAGE;

const KIND_BYTES: u32 = 1;
const URGENT_BYTES: u32 = 1;
const BITS_A_BYTE_HOLDS: u32 = 7;

const fn spelled(value: u64) -> u32 {
    let bits = u64::BITS.saturating_sub(value.leading_zeros());
    if bits == 0 { 1 } else { bits.div_ceil(BITS_A_BYTE_HOLDS) }
}

#[must_use]
pub fn most_call(rows: u32, tokens: u32) -> u64 {
    let (rows, tokens, number) = (u64::from(rows), u64::from(tokens), spelled(u64::from(u32::MAX)));
    let row = tokens.saturating_mul(u64::from(number)).saturating_add(u64::from(spelled(tokens)));
    let head = [KIND_BYTES, spelled(u64::MAX), URGENT_BYTES, number, spelled(rows)];
    head.into_iter()
        .map(u64::from)
        .fold(0, u64::saturating_add)
        .saturating_add(rows.saturating_mul(row))
        .min(MOST_MESSAGE)
}
