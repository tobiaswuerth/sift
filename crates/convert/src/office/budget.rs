use std::cell::Cell;

use crate::fault::ConvertFault;

const MOST_PARTS_AT_ONCE: usize = 1 << 19;
const TOO_MANY_PARTS: &str = "a table or a note holds more parts than the converter keeps at once: split the file";

#[derive(Clone, Default)]
pub(crate) struct PartBudget {
    parts: Cell<usize>,
}

impl PartBudget {
    pub(crate) fn take(&self) -> Result<(), ConvertFault> {
        let parts = self.parts.get().saturating_add(1);
        if parts > MOST_PARTS_AT_ONCE {
            return Err(ConvertFault::Refused(TOO_MANY_PARTS.to_owned()));
        }
        self.parts.set(parts);
        Ok(())
    }

    pub(crate) fn release(&self, parts: usize) {
        self.parts.set(self.parts.get().saturating_sub(parts));
    }

    pub(crate) fn back_to(&self, before: &Self) {
        self.parts.set(before.parts.get());
    }
}
