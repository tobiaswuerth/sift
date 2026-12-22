use crate::fault::ConvertFault;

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

    pub(crate) fn settle(&mut self) {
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

    pub(crate) fn hide(&mut self, first: u32, last: u32) -> Result<(), ConvertFault> {
        if self.bands.len() >= MOST_BANDS {
            return Err(ConvertFault::Refused(format!("a sheet hides more than {MOST_BANDS} column ranges")));
        }
        self.bands.push(Band { first, last });
        Ok(())
    }
}
