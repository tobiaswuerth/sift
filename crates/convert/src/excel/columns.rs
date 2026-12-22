use std::io::Read;

use super::reference::column;
use crate::fault::ConvertFault;
use crate::office::xml::{Events, Namespace, Tag};

const MOST_BANDS: usize = 1 << 14;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Band {
    first: u32,
    last: u32,
}

#[derive(Default)]
pub(crate) struct Hidden {
    bands: Vec<Band>,
}

impl Hidden {
    pub(crate) fn holds(&self, column: u32) -> bool {
        let after = self.bands.partition_point(|band| band.last < column);
        self.bands.get(after).is_some_and(|band| band.first <= column)
    }

    pub(super) fn read<R: Read>(&mut self, events: &mut Events<R>) -> Result<(), ConvertFault> {
        while let Some(child) = events.child()? {
            if child.is(Namespace::Sheet, "col") && child.flagged(Namespace::Unbound, "hidden") {
                self.add(&child)?;
            }
            events.skip()?;
        }
        Ok(())
    }

    pub(super) fn settle(&mut self) {
        self.bands.sort_unstable();
        let mut settled: Vec<Band> = Vec::with_capacity(self.bands.len());
        for band in self.bands.drain(..) {
            match settled.last_mut() {
                Some(last) if band.first <= last.last.saturating_add(1) => last.last = last.last.max(band.last),
                Some(_) | None => settled.push(band),
            }
        }
        self.bands = settled;
    }

    fn add(&mut self, element: &Tag) -> Result<(), ConvertFault> {
        let bound = |name: &str| element.attribute(Namespace::Unbound, name).and_then(column);
        let band = bound("min").zip(bound("max")).map(|(first, last)| Band { first, last });
        let band = band.filter(|band| band.first <= band.last).ok_or_else(|| {
            let written = |name: &str| element.attribute(Namespace::Unbound, name).unwrap_or_default().to_owned();
            ConvertFault::Refused(format!(
                "a hidden column range cannot be read: it runs from `{}` to `{}`",
                written("min"),
                written("max")
            ))
        })?;
        self.hide(band.first, band.last)
    }

    pub(crate) fn hide(&mut self, first: u32, last: u32) -> Result<(), ConvertFault> {
        if self.bands.len() >= MOST_BANDS {
            return Err(ConvertFault::Refused(format!("a sheet hides more than {MOST_BANDS} column ranges")));
        }
        self.bands.push(Band { first, last });
        Ok(())
    }
}
