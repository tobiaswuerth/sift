use std::mem::size_of;

use super::rich::{MOST_CELL_BYTES, rich};
use crate::fault::ConvertFault;
use crate::office::package::OfficeFile;
use crate::office::xml::Namespace;

const MOST_SHARED_BYTES: usize = 64 << 20;

#[derive(Default)]
pub(super) struct Strings {
    text: String,
    ends: Vec<usize>,
}

impl Strings {
    pub(super) fn get(&self, index: usize) -> Option<&str> {
        let end = *self.ends.get(index)?;
        let start = match index.checked_sub(1) {
            Some(before) => *self.ends.get(before)?,
            None => 0,
        };
        self.text.get(start..end)
    }

    fn add(&mut self, text: &str) -> Result<(), ConvertFault> {
        let spent = self
            .text
            .len()
            .saturating_add(text.len())
            .saturating_add(self.ends.len().saturating_mul(size_of::<usize>()));
        if spent > MOST_SHARED_BYTES {
            return Err(ConvertFault::Refused(format!(
                "the workbook's shared strings hold more than {} MiB, more than the converter reads",
                MOST_SHARED_BYTES >> 20
            )));
        }
        self.text.push_str(text);
        self.ends.push(self.text.len());
        Ok(())
    }
}

pub(super) fn read(package: &mut OfficeFile<'_>, part: Option<&str>) -> Result<Strings, ConvertFault> {
    let mut strings = Strings::default();
    let Some(part) = part else { return Ok(strings) };
    let mut events = package.part(part)?;
    events.root()?;
    let long = || ConvertFault::Refused(format!("a shared string holds more than {MOST_CELL_BYTES} bytes"));
    while let Some(child) = events.child()? {
        if child.is(Namespace::Sheet, "si") {
            strings.add(&rich(&mut events, &long)?)?;
        } else {
            events.skip()?;
        }
    }
    Ok(strings)
}
