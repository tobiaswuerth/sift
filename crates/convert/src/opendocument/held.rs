use std::cell::Cell;

use crate::blocks::{MOST_TEXT, TOO_MUCH_TEXT};
use crate::fault::ConvertFault;

#[derive(Default)]
pub(super) struct HeldText {
    bytes: Cell<usize>,
}

impl HeldText {
    pub(super) fn take(&self, more: usize) -> Result<(), ConvertFault> {
        let bytes = self.bytes.get().checked_add(more).filter(|bytes| *bytes <= MOST_TEXT);
        self.bytes.set(bytes.ok_or_else(|| ConvertFault::Refused(TOO_MUCH_TEXT.to_owned()))?);
        Ok(())
    }

    pub(super) fn release(&self, bytes: usize) {
        self.bytes.set(self.bytes.get().saturating_sub(bytes));
    }
}
