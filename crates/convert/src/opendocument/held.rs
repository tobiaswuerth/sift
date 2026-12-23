use std::cell::Cell;

use sift_core::num::far;

use crate::blocks::{MOST_TEXT, grown, too_much_text};
use crate::fault::ConvertFault;

#[derive(Default)]
pub(super) struct HeldText {
    bytes: Cell<usize>,
}

impl HeldText {
    pub(super) fn take(&self, more: usize) -> Result<(), ConvertFault> {
        self.bytes.set(grown(self.bytes.get(), more)?);
        Ok(())
    }

    pub(super) fn release(&self, bytes: usize) {
        self.bytes.set(self.bytes.get().saturating_sub(bytes));
    }
}

pub(super) fn repeated_bytes(bytes: usize, times: u32) -> Result<usize, ConvertFault> {
    bytes.checked_mul(far(u64::from(times))).filter(|bytes| *bytes <= MOST_TEXT).ok_or_else(too_much_text)
}
