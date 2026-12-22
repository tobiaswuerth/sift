use std::fmt::Display;

use crate::fault::Fault;

const RANDOM_BYTES: usize = 24;

pub fn fresh() -> Result<String, Fault> {
    fresh_from(getrandom::fill)
}

pub fn fresh_from<E: Display>(fill: impl FnOnce(&mut [u8]) -> Result<(), E>) -> Result<String, Fault> {
    let mut bytes = [0_u8; RANDOM_BYTES];
    fill(&mut bytes).map_err(|error| Fault::Failed(format!("no random token could be made: {error}")))?;
    let digits = bytes.iter().flat_map(|byte| [byte >> 4, byte & 15]);
    Ok(digits.filter_map(|digit| char::from_digit(u32::from(digit), 16)).collect())
}
